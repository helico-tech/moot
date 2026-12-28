//! The data folder: `server.db`, and a folder for each workspace. contract.md, section 2.

use std::fs::{self, DirBuilder, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use moot_api::{Account, ApiError, ErrorCode, EventBody, ServerWorkspace, UserRef};
use rustix::fs::OFlags;

use crate::log::{self, Own, Request, event, within};
use crate::ops::first_things;
use crate::store::{self, Error, Handles, Kind, Out, Result, Sent, Store, Transaction, Uid};
use crate::{App, Server, Settings, Shared, auth, push};

/// The server's database.
pub const SERVER_DB: &str = "server.db";
/// That of a workspace, in the folder with its number. Directly in the data folder it is from before 0.4.0.
pub const WORKSPACE_DB: &str = "moot.db";
/// What is asked at an address that nobody has: see `Server::nowhere`. It has nothing in it, and each start makes a new one.
const NOWHERE_DB: &str = "nowhere.db";
const WORKSPACES: &str = "workspaces";
const POSTGRES: &str = "postgres.instance";
const PENDING: &str = "postgres.instance.new";
const WRONG_DATABASE: &str = "The data folder and database do not belong together. Check the storage settings.";

/// Who makes a workspace: its first owner.
pub struct Owner {
    pub account_id: i64,
    pub uid: Uid,
    pub handle: String,
    pub name: String,
}

impl Owner {
    pub fn of(account: &Account, uid: Uid) -> Self {
        Self { account_id: account.id, uid, handle: account.handle.clone(), name: account.name.clone() }
    }
}

impl Server {
    /// Opens a data folder that this process holds, or fills a new one, and puts right what a crash or a backup left. When
    /// something is missing, or is from a newer moot, it changes nothing but that a moot from before 0.4.0 is put aside.
    pub async fn open(data: &Path, settings: Settings) -> Result<Self> {
        Self::open_with_uploads(data, settings, crate::uploads::Uploads::default()).await
    }

    pub async fn open_with_uploads(data: &Path, settings: Settings, uploads: crate::uploads::Uploads) -> Result<Self> {
        if read_marker(&data.join(POSTGRES))?.is_some() || read_marker(&data.join(PENDING))?.is_some() {
            return Err(Error::Start(WRONG_DATABASE.into()));
        }
        if let Some(aside) = put_aside(data)? {
            event::server::old_data { folder: Own::folder(&aside) }.log();
        }
        look(data)?;
        let file = data.join(SERVER_DB);
        let accounts = named(&file, Store::open(&file, Kind::Server, settings.clock.clone()))?;
        let remote = uploads.open(&accounts).await?;
        let nowhere = data.join(NOWHERE_DB);
        for ending in ["", "-wal", "-shm"] {
            match fs::remove_file(data.join(format!("{NOWHERE_DB}{ending}"))) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        let nowhere = named(&nowhere, Store::open(&nowhere, Kind::Workspace, settings.clock.clone()))?;
        let mut server = Self::new(Shared::new(accounts, settings), Some(data.join(WORKSPACES)), nowhere);
        server.remote = remote;
        within(Request::behind("start", None), server.repair()).await?;
        within(Request::behind("start", None), server.what_goes()).await?;
        Ok(server)
    }

    /// The caller holds the instance lock for the entire life of this server.
    pub async fn open_postgres(
        data: &Path,
        settings: Settings,
        uploads: crate::uploads::Uploads,
        db: store::Database,
        initialize: bool,
    ) -> Result<Self> {
        let marker = read_marker(&data.join(POSTGRES))?;
        let pending = read_marker(&data.join(PENDING))?;
        let folder = data.join(WORKSPACES);
        if data.join(SERVER_DB).try_exists()?
            || data.join(WORKSPACE_DB).try_exists()?
            || (marker.is_some() && pending.is_some())
            || (marker.is_none() && !names(&folder)?.is_empty())
        {
            return Err(Error::Start(WRONG_DATABASE.into()));
        }
        let new = initialize && marker.is_none() && pending.is_none();
        let (instance, accounts) = db.start(settings.clock.clone(), new).await?;
        let local = accounts.read(store::uploads::local_identity).await?;
        if !uploads.is_local()
            && (local.is_some() || pending.is_some() || marker.as_ref().is_some_and(|id| id != &instance.identity))
        {
            return Err(Error::Start(WRONG_DATABASE.into()));
        }
        let remote = uploads.open(&accounts).await?;
        if remote.is_none() {
            claim_local(data, &accounts, &instance.identity, local, marker, pending).await?;
        } else if marker.is_none() {
            write_marker(data, POSTGRES, &instance.identity)?;
        }
        let nowhere = instance.nowhere();
        let mut server = Self::new(Shared::new(accounts, settings), Some(folder), nowhere);
        server.postgres = Some(Arc::new(instance));
        server.remote = remote;
        within(Request::behind("start", None), server.repair()).await?;
        within(Request::behind("start", None), server.what_goes()).await?;
        Ok(server)
    }

    /// A line for each deleted workspace: when it goes for good.
    async fn what_goes(&self) -> Result<()> {
        let soonest = self.soonest();
        for one in self.accounts.read(move |tx| store::deleted_workspaces(tx, soonest)).await? {
            let goes = Own::moment(one.gone_at.map_or(soonest, |at| at.max(soonest)));
            event::server::workspace_goes { workspace: one.id, goes }.log();
        }
        Ok(())
    }

    /// Before anybody can ask for anything: what is not ready is finished or goes, and what the server's database knows of each
    /// workspace is what that says itself.
    async fn repair(&self) -> Result<()> {
        let Some(folder) = &self.folder else { return Ok(()) };
        for place in self.accounts.read(store::workspaces).await?.into_iter().filter(|place| !place.ready) {
            let whole = match &self.postgres {
                Some(db) => db.exists(place.id).await?,
                None => folder.join(place.id.to_string()).join(WORKSPACE_DB).exists(),
            };
            if !whole {
                remove(&folder.join(format!("{}.new", place.id)))?;
            }
            let end = move |tx: &Transaction, out: &mut Out| match whole {
                true => store::make_ready(tx, out, place.id),
                false => store::remove_unready(tx, place.id).map(drop),
            };
            self.accounts.write(end).await?;
            repaired(place.id, if whole { "workspace_ready" } else { "workspace_removed" }, None);
        }
        let places = self.accounts.read(store::workspaces).await?;
        for name in names(folder)? {
            if !places.iter().any(|place| place.id.to_string() == name) {
                event::server::strange_folder { folder: Own::folder(&folder.join(name)) }.log();
            }
        }
        let now = self.clock.now();
        let handles = Arc::new(self.accounts.read(move |tx| store::handles(tx, now)).await?);
        for place in places {
            let id = place.id;
            if place.is_deleted {
                // A lost binding must not turn a remote purge into a local-only deletion.
                let file = folder.join(id.to_string()).join(WORKSPACE_DB);
                let prefix = self.remote.as_ref().map(|remote| remote.namespace(id));
                if let Some(db) = &self.postgres {
                    if db.exists(id).await? {
                        db.workspace(id).read(move |tx| store::uploads::check_namespace(tx, prefix.as_deref())).await?;
                    }
                } else {
                    store::uploads::check_deleted(&file, prefix.as_deref())?;
                }
                continue;
            }
            let one = self.open_one(folder, id, &place.address, &handles);
            let (app, says) = within(Request::behind("start", Some(id)), one).await?;
            // Say what each database put right only once its own transaction has committed.
            if says.place_changed {
                repaired(id, "workspace_place", None);
            }
            for &account in &says.handles_changed {
                repaired(id, "handle", account);
            }
            let renamed = says.name != place.name;
            let changes = self.accounts.write(move |tx, _| says.note(tx, id)).await?;
            for (account, is_in) in changes {
                repaired(id, if is_in { "is_in" } else { "is_out" }, Some(account));
            }
            if renamed {
                repaired(id, "workspace_name", None);
            }
            self.add(app);
        }
        Ok(())
    }

    /// Opens a workspace that is whole, brings it to this version and gives everybody in it the handle of their account. With it comes what
    /// the server's database has to know of it.
    async fn open_one(&self, folder: &Path, id: i64, address: &str, handles: &Arc<Handles>) -> Result<(App, Says)> {
        let file = folder.join(id.to_string()).join(WORKSPACE_DB);
        let workspace = match &self.postgres {
            Some(db) => db.workspace(id),
            None => named(&file, Store::open(&file, Kind::Workspace, self.clock.clone()))?,
        };
        let app = self.app(id, address, workspace);
        let (accounts, at) = (handles.clone(), address.to_string());
        let prefix = self.remote.as_ref().map(|remote| remote.namespace(id));
        let (people, name, place_changed, handles_changed) = app
            .store
            .write(move |tx, out| {
                store::uploads::check_namespace(tx, prefix.as_deref())?;
                // From before 0.7.0: what stands in its events has other names, so nobody goes on with those.
                let place_changed = store::set_place(tx, id, &at)?;
                if place_changed {
                    store::start_over(tx)?;
                }
                let handles_changed = settle(tx, out, &accounts, None)?;
                push::make_key(tx)?;
                Ok((store::people(tx)?, store::workspace(tx)?.name, place_changed, handles_changed))
            })
            .await?;
        self.prepare_local_uploads(id)?;
        let unknown = people.iter().filter(|(uid, ..)| !handles.of.contains_key(uid));
        let unknown: Vec<_> = unknown.map(|(_, id, _)| *id).collect();
        if !unknown.is_empty() {
            let (people, users) = (unknown.len() as i64, Own::ids(&unknown));
            event::server::no_account { workspace: id, people, users }.log();
        }
        let active = people.into_iter().filter(|(.., active)| *active).map(|(uid, ..)| uid).collect();
        Ok((app, Says { active, name, place_changed, handles_changed }))
    }

    /// Opens a deleted workspace again, as a start does. Whoever calls it holds the `turn`, and knows that nobody holds the old one. It is
    /// there again once `end` is written with what it says; when that fails it stays deleted.
    pub(crate) async fn reopen<T: Send + 'static>(
        &self,
        one: &ServerWorkspace,
        end: impl FnOnce(&Transaction, &mut Out) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let folder = match &self.postgres {
            Some(db) if db.exists(one.id).await? => {
                db.restore(one.id).await?;
                self.folder.as_ref()
            }
            Some(_) => None,
            None => self.folder.as_ref().filter(|all| all.join(one.id.to_string()).join(WORKSPACE_DB).exists()),
        };
        let Some(folder) = folder else {
            let text = format!("The data of /{} is not there any more.", one.address);
            return Err(ApiError::new(ErrorCode::Conflict, text).into());
        };
        let (id, now) = (one.id, self.clock.now());
        let handles = Arc::new(self.accounts.read(move |tx| store::handles(tx, now)).await?);
        let (app, says) = self.open_one(folder, id, &one.address, &handles).await?;
        self.step().await;
        let written = self.accounts.write(move |tx, out| {
            says.note(tx, id)?;
            store::restore_workspace(tx, id)?;
            end(tx, out)
        });
        let done = written.await?;
        self.step().await;
        self.senders.start_in(&app).await;
        self.add(app);
        Ok(done)
    }

    /// Takes away for good the deleted workspaces whose time is over: contract.md, section 2, "A deleted workspace". What does not go now goes
    /// the next time.
    pub(crate) async fn end_deleted(&self) {
        let (now, soonest) = (self.clock.now(), self.soonest());
        let deleted = match self.accounts.read(move |tx| store::deleted_workspaces(tx, soonest)).await {
            Ok(deleted) => deleted,
            Err(e) => {
                let (what, cause) = ("deleted_workspaces", (&e).into());
                return event::server::not_cleaned { what, workspace: None, cause }.log();
            }
        };
        for one in deleted.into_iter().filter(|one| one.gone_at.is_some_and(|at| at <= now)) {
            let id = one.id;
            let purge = self.remote.as_ref().map(|remote| remote.purge(id));
            match self.end_one(one, purge).await {
                Ok(true) => event::server::workspace_gone { workspace: id }.log(),
                Ok(false) => continue,
                Err(e) => {
                    let (what, workspace) = ("deleted_workspace", Some(id));
                    event::server::not_cleaned { what, workspace, cause: (&e).into() }.log();
                }
            }
        }
    }

    async fn end_one(&self, one: ServerWorkspace, purge: Option<impl Future<Output = Result<()>>>) -> Result<bool> {
        let turn = self.turn.lock().await;
        let (id, now, soonest) = (one.id, self.clock.now(), self.soonest());
        // Someone could have restored this one while we were purging an earlier one.
        let still_over = move |tx: &Transaction| -> Result<bool> {
            Ok(store::workspace_at(tx, &one.address, soonest)?.is_some_and(|current| {
                current.id == id && current.deleted_at == one.deleted_at && current.gone_at.is_some_and(|at| at <= now)
            }))
        };
        if !self.is_let_go(id) || !self.accounts.read(still_over.clone()).await? {
            return Ok(false);
        }
        if let Some(db) = &self.postgres {
            db.remove(id).await?;
        }
        if let Some(folder) = &self.folder {
            let own = folder.join(id.to_string());
            // First what makes it a workspace: nobody restores half of one.
            match fs::remove_file(own.join(WORKSPACE_DB)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
            log::on_a_thread(move || remove(&own)).await??;
            if purge.is_some() && folder.try_exists()? {
                sync(folder)?;
            }
            self.step().await;
        }
        // Without moot.db restoration is impossible. Keep the address reserved until the purge succeeds.
        let _turn = if let Some(purge) = purge {
            drop(turn);
            purge.await?;
            self.turn.lock().await
        } else {
            turn
        };
        self.accounts
            .write(move |tx, _| {
                if !still_over(tx)? {
                    return Ok(false);
                }
                store::remove_deleted(tx, id)?;
                Ok(true)
            })
            .await
    }

    /// Makes a workspace. Whoever calls it holds the `turn`, and goes on when the client has gone: contract.md, section 2, "When a
    /// write needs both databases". `may` stands in the transaction that holds the address: when it fails, nothing is made.
    pub async fn make(
        &self,
        owner: Owner,
        name: String,
        address: String,
        may: impl FnOnce(&Transaction) -> Result<Option<store::Actor>> + Send + 'static,
    ) -> Result<App> {
        let above = match &self.folder {
            Some(folder) => names(folder)?.iter().filter_map(|name| number(name)).max().unwrap_or(0),
            None => 0,
        };
        let (held, called, now) = (address.clone(), name.clone(), self.clock.now());
        let hold = self.accounts.write(move |tx, _| {
            let actor = may(tx)?;
            store::add_workspace(tx, above, &held, &called, now, actor)
        });
        let id = hold.await?;
        self.step().await;
        match self.fill(id, owner, name, &address).await {
            Ok(app) => {
                self.add(app.clone());
                Ok(app)
            }
            Err(e) => {
                // A lost commit reply is not proof of failure. Startup repairs the reservation
                // if the complete workspace schema was published, or releases it otherwise.
                if let Some(db) = &self.postgres
                    && !matches!(db.exists(id).await, Ok(false))
                {
                    return Err(e);
                }
                self.unmake(id).await;
                Err(e)
            }
        }
    }

    async fn fill(&self, id: i64, owner: Owner, name: String, address: &str) -> Result<App> {
        let account_id = owner.account_id;
        let now = self.clock.now();
        let at = address.to_string();
        let prefix = self.remote.as_ref().map(|remote| remote.namespace(id));
        let first = move |tx: &Transaction, out: &mut Out| {
            if let Some(prefix) = prefix {
                store::uploads::set_namespace(tx, &prefix)?;
            }
            store::set_place(tx, id, &at)?;
            first_things(tx, out, &owner, &name, now)
        };
        let store = match (&self.postgres, &self.folder) {
            (Some(db), _) => {
                let store = db.workspace(id);
                store.initialize(first).await?;
                if !db.exists(id).await? {
                    return Err(Error::Other("The new workspace schema is missing.".into()));
                }
                self.prepare_local_uploads(id)?;
                store
            }
            (None, None) => {
                let store = Store::in_memory(Kind::Workspace, self.clock.clone())?;
                store.write(first).await?;
                store
            }
            (None, Some(folder)) => {
                let (new, whole) = (folder.join(format!("{id}.new")), folder.join(id.to_string()));
                make_folder(folder)?;
                DirBuilder::new().mode(0o700).create(&new)?;
                self.step().await;
                // Closed again at the end of this line: then all of it is in the one file.
                Store::open(&new.join(WORKSPACE_DB), Kind::Workspace, self.clock.clone())?.write(first).await?;
                self.step().await;
                for name in names(&new)? {
                    File::open(new.join(name))?.sync_all()?;
                }
                sync(&new)?;
                fs::rename(&new, &whole)?;
                sync(folder)?;
                self.step().await;
                Store::open(&whole.join(WORKSPACE_DB), Kind::Workspace, self.clock.clone())?
            }
        };
        let ready = self.accounts.write(move |tx, out| {
            store::make_ready(tx, out, id)?;
            store::add_membership(tx, account_id, id)
        });
        ready.await?;
        self.step().await;
        Ok(self.app(id, address, store))
    }

    /// Postgres does not create a workspace folder. Make its whole path durable before any upload,
    /// including when opening a workspace whose creation was interrupted after the schema commit.
    fn prepare_local_uploads(&self, id: i64) -> Result<()> {
        if self.postgres.is_some() && self.remote.is_none() {
            let Some(folder) = &self.folder else { return Err(Error::Start(WRONG_DATABASE.into())) };
            let own = folder.join(id.to_string());
            let files = own.join("files");
            make_folder(&files)?;
            sync(&files)?;
            sync(&own)?;
            sync(folder)?;
            if let Some(data) = folder.parent() {
                sync(data)?;
            }
        }
        Ok(())
    }

    /// Removes what was made of a workspace that did not get ready. What cannot be removed now goes at the next start.
    async fn unmake(&self, id: i64) {
        let removed = self.accounts.write(move |tx, _| store::remove_unready(tx, id)).await;
        let folders = match (removed, &self.folder) {
            (Ok(true), Some(folder)) => [folder.join(format!("{id}.new")), folder.join(id.to_string())],
            (Err(e), _) => return event::server::not_removed { workspace: id, cause: (&e).into() }.log(),
            _ => return,
        };
        for folder in folders {
            if let Err(e) = remove(&folder) {
                event::server::not_removed { workspace: id, cause: (&e).into() }.log();
            }
        }
    }
}

/// One database identity, and for local uploads a second, independent identity on the next line.
fn read_marker(path: &Path) -> Result<Option<String>> {
    const MAX: u64 = 43 + 1 + 43;
    let flags = (OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY).bits() as i32;
    let file = match File::options().read(true).custom_flags(flags).open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        file => file?,
    };
    let info = file.metadata()?;
    if !info.is_file() || info.nlink() != 1 || info.len() > MAX {
        return Err(Error::Start(WRONG_DATABASE.into()));
    }
    let mut text = String::new();
    file.take(MAX + 1).read_to_string(&mut text)?;
    if text.len() as u64 != info.len() || !text.splitn(2, '\n').all(auth::is_secret) {
        return Err(Error::Start(WRONG_DATABASE.into()));
    }
    Ok(Some(text))
}

/// The data folder is locked. Never expose a partial marker, even if the write runs out of space.
fn write_marker(data: &Path, name: &str, text: &str) -> Result<()> {
    let temp = data.join(format!("{POSTGRES}.tmp-{}", auth::secret()?));
    let mut file = File::options().create_new(true).write(true).mode(0o600).open(&temp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    fs::rename(temp, data.join(name))?;
    Ok(sync(data)?)
}

/// The pending marker is durable before the database commit. After a lost reply only that folder
/// can finish the claim. A published marker without its database row is never a new claim.
async fn claim_local(
    data: &Path,
    accounts: &Arc<Store>,
    database: &str,
    saved: Option<String>,
    marker: Option<String>,
    pending: Option<String>,
) -> Result<()> {
    let wrong = || Error::Start("Local uploads need the original data folder.".into());
    let found = match marker.as_ref().or(pending.as_ref()) {
        Some(text) => {
            let (db, identity) = text.split_once('\n').ok_or_else(wrong)?;
            if db != database || identity == database {
                return Err(wrong());
            }
            Some(identity)
        }
        None => None,
    };
    if let Some(saved) = saved {
        if found != Some(saved.as_str()) {
            return Err(wrong());
        }
    } else {
        if marker.is_some() || accounts.read(store::uploads::has_workspaces).await? {
            return Err(wrong());
        }
        // A previous attempt that did not commit has no claim. Never take a new identity from disk.
        let identity = auth::secret()?;
        write_marker(data, PENDING, &format!("{database}\n{identity}"))?;
        accounts.write(move |tx, _| store::uploads::bind_local(tx, &identity)).await?;
    }
    if marker.is_none() {
        fs::rename(data.join(PENDING), data.join(POSTGRES))?;
        sync(data)?;
    }
    Ok(())
}

fn repaired(id: i64, what: &'static str, account: Option<i64>) {
    event::server::repaired { what, workspace: Some(id), account }.log();
}

/// What a workspace says about itself, for the server's database and the log of the start.
struct Says {
    /// Who is in it.
    active: Vec<Uid>,
    name: String,
    place_changed: bool,
    handles_changed: Vec<Option<i64>>,
}

impl Says {
    fn note(&self, tx: &Transaction, id: i64) -> Result<Vec<(i64, bool)>> {
        let changes = store::set_memberships(tx, id, &self.active)?;
        store::call_workspace(tx, id, &self.name)?;
        Ok(changes)
    }
}

/// Gives everybody in a workspace the handle of their account, and takes the one of somebody who is coming from whoever has it.
/// Gives the account of each user that changed, or `None` for a bot or a person the server does not know.
pub fn settle(tx: &Transaction, out: &mut Out, accounts: &Handles, coming: Option<&str>) -> Result<Vec<Option<i64>>> {
    let changes = store::handle_changes(tx, accounts, coming)?;
    store::set_handles(tx, &changes)?;
    let mut changed = Vec::new();
    for (id, _) in changes {
        let user = store::user(tx, &UserRef::Id(id))?;
        changed.push(store::uid_of(tx, id)?.and_then(|uid| accounts.ids.get(&uid).copied()));
        out.events.push(Sent::to_everyone(EventBody::UserUpdated { user }));
    }
    Ok(changed)
}

/// Whether a server can open this folder: every database that should be there is, and none is from a newer moot. Changes nothing.
fn look(data: &Path) -> Result<()> {
    let (file, folder) = (data.join(SERVER_DB), data.join(WORKSPACES));
    named(&file, store::refuse_newer(&file, Kind::Server))?;
    let places = if file.exists() { named(&file, store::workspaces_in(&file))? } else { None };
    let Some(places) = places else {
        if names(&folder)?.is_empty() {
            return Ok(());
        }
        let text = format!("{SERVER_DB} is missing in {}. Put it back from a backup.", data.display());
        return Err(Error::Start(text));
    };
    for place in places.into_iter().filter(|place| !place.is_deleted) {
        let own = folder.join(place.id.to_string());
        let db = own.join(WORKSPACE_DB);
        if (place.ready || own.exists()) && !db.exists() {
            let text =
                format!("The data of /{} is missing: {}. Put it back from a backup.", place.address, db.display());
            return Err(Error::Start(text));
        }
        named(&db, store::refuse_newer(&db, Kind::Workspace))?;
    }
    Ok(())
}

/// Moves what a moot from before 0.4.0 left into a folder of its own, and says which. `None`: there is nothing of it. Its
/// database goes last, so a start after a crash goes on where this one stopped.
fn put_aside(data: &Path) -> Result<Option<PathBuf>> {
    if !data.join(WORKSPACE_DB).exists() {
        return Ok(None);
    }
    let old = |name: &String| {
        ["files", "moot.db-wal", "moot.db-shm"].contains(&name.as_str()) || name.starts_with("moot.db.v")
    };
    let mut moving: Vec<_> = names(data)?.into_iter().filter(old).collect();
    moving.sort();
    moving.push(WORKSPACE_DB.into());
    // Nothing is ever put in the place of something that is there.
    let is_free = |folder: &PathBuf| moving.iter().all(|name| fs::symlink_metadata(folder.join(name)).is_err());
    let aside = (1..).map(|n| match n {
        1 => data.join("before-0.4.0"),
        n => data.join(format!("before-0.4.0-{n}")),
    });
    let Some(aside) = aside.take(1000).find(is_free) else {
        return Err(Error::Start(format!("Cannot find a place in {} for the data from before 0.4.0.", data.display())));
    };
    make_folder(&aside)?;
    for name in moving {
        if name == WORKSPACE_DB {
            sync(&aside)?;
            sync(data)?;
        }
        fs::rename(data.join(&name), aside.join(&name))
            .map_err(|e| Error::Start(format!("Cannot move {name} from before 0.4.0 to {}: {e}", aside.display())))?;
    }
    sync(&aside)?;
    sync(data)?;
    Ok(Some(aside))
}

/// The names of what is in a folder. None when it is not there.
fn names(folder: &Path) -> Result<Vec<String>> {
    match fs::read_dir(folder) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        all => all?
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect::<io::Result<_>>()
            .map_err(Error::from),
    }
}

/// The number that a folder of a workspace has, also one that was never finished. Ids stay below 2^53.
fn number(name: &str) -> Option<i64> {
    let id = name.strip_suffix(".new").unwrap_or(name).parse().ok()?;
    (id < 1 << 52).then_some(id)
}

/// Makes a folder that only its owner can look into, when it is not there yet.
pub fn make_folder(folder: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(folder)
}

/// What a folder has in it is on disk after this.
pub fn sync(folder: &Path) -> io::Result<()> {
    File::open(folder)?.sync_all()
}

fn remove(folder: &Path) -> Result<()> {
    match fs::remove_dir_all(folder) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Says which file it is about when SQLite cannot do something with it.
fn named<T>(file: &Path, done: Result<T>) -> Result<T> {
    done.map_err(|e| match e {
        Error::Sql(_) => Error::Start(format!("Cannot open {}: {e}", file.display())),
        e => e,
    })
}

/// The database of a server that is set up here, for a command that runs beside it. `Err` says why there is none.
pub fn beside(data: &Path, settings: &Settings) -> Result<Option<Arc<Store>>> {
    let file = data.join(SERVER_DB);
    if data.join(WORKSPACE_DB).exists() {
        return Err(Error::Start("This folder is from before 0.4.0. Run moot serve on it once.".into()));
    }
    // Not `exists`: that takes a folder that this user may not look into for an empty one.
    if !file.try_exists().map_err(|e| Error::Start(format!("Cannot open {}: {e}", file.display())))? {
        return Ok(None);
    }
    Store::beside(&file, Kind::Server, settings.clock.clone()).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Clock, uploads::Uploads};
    use moot_api::Time;
    use std::time::Duration;

    #[test]
    fn postgres_markers_are_bounded_regular_files_not_links() -> Result<()> {
        let data = tempfile::tempdir()?;
        let path = data.path().join(POSTGRES);
        let other = data.path().join("other");
        let marker = format!("{}\n{}", auth::secret()?, auth::secret()?);
        write_marker(data.path(), POSTGRES, &marker)?;
        assert_eq!(read_marker(&path)?, Some(marker));
        fs::rename(&path, &other)?;
        std::os::unix::fs::symlink(&other, &path)?;
        assert!(read_marker(&path).is_err());
        fs::remove_file(&other)?;
        assert!(read_marker(&path).is_err());
        fs::remove_file(&path)?;
        File::create(&path)?.set_len(4096)?;
        assert!(read_marker(&path).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn a_remote_purge_allows_another_restore_and_keeps_its_tombstone_on_failure() {
        let data = tempfile::tempdir().unwrap();
        let settings = Settings { clock: Clock::stopped_at(Time(0)), ..Default::default() };
        let server = Server::open_with_uploads(data.path(), settings, Uploads::in_memory()).await.unwrap();
        let by = server
            .accounts
            .write(|tx, _| {
                let admin = store::NewAccount { uid: [1; 16], handle: "test", name: "Test", server_admin: true };
                store::add_account(tx, &admin, Time(0))
            })
            .await
            .unwrap();
        for address in ["dock", "harbour"] {
            let _turn = server.turn.lock().await;
            let owner = Owner { account_id: by, uid: [1; 16], handle: "test".into(), name: "Test".into() };
            let id = server.make(owner, address.into(), address.into(), |_| Ok(None)).await.unwrap().id;
            server.accounts.write(move |tx, _| store::delete_workspace(tx, id, by, Time(0))).await.unwrap();
            server.remove(address);
        }
        server.clock.advance(Duration::from_secs(14 * 86_400));
        let soonest = server.soonest();
        let deleted = || server.accounts.read(move |tx| store::deleted_workspaces(tx, soonest));
        let mut both = deleted().await.unwrap();
        let one = both.pop().unwrap();
        let other = both.pop().unwrap();
        let remote = server.remote.as_ref().unwrap();
        let (id, key, staged) = (one.id, "a".repeat(64), data.path().join("staged"));
        fs::write(&staged, b"upload").unwrap();
        remote.put(id, &key, &staged).await.unwrap();
        // The purge cannot finish until the other workspace has been restored.
        let purge = async {
            let _turn = server.turn.try_lock().expect("the purge still holds the server's turn");
            assert!(server.reopen(&one, |_, _| Ok(())).await.is_err());
            server.reopen(&other, |_, _| Ok(())).await.unwrap();
            Err(io::Error::other("interrupted purge").into())
        };
        assert!(server.end_one(one.clone(), Some(purge)).await.is_err());
        assert_eq!(deleted().await.unwrap(), [one]);
        assert!(remote.read(id, &key, 0, 6).await.is_ok());
        // The rest of the original list is stale. Never remove the restored workspace's database.
        let purge = remote.purge(other.id);
        assert!(!server.end_one(other.clone(), Some(purge)).await.unwrap());
        server.end_deleted().await;
        assert!(deleted().await.unwrap().is_empty());
        assert!(remote.read(id, &key, 0, 6).await.is_err());
        assert!(data.path().join(WORKSPACES).join(other.id.to_string()).join(WORKSPACE_DB).exists());
    }
}
