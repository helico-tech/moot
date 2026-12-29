//! Browser effects stay in this Server turn. Neither the cookie nor the key crosses into a workspace.
use super::{Command, Request, Result, Server, json, unavailable};
use moot_api::{
    DeletePasskey, Done, Finish, FinishPasskey, KeepPasskey, MakeSignInLink, MyWorkspace, Nothing, RevokeSession,
    ServerInfo, SetupDone, Start, StartSetup, Time, UpdatePasskey, UseSignInLink,
};
use moot_server::{
    Clock, VERSION, credentials,
    identity::{Asks, FRESH, SignedIn},
    input,
    passkeys::{self, Person, Site, What, Whose},
    row::Row,
    secrets,
    session::{self, Opening, Wanted, Way},
    store::{self, lifecycle},
    text,
};
use serde_json::Value;

impl Request {
    fn opening(&self, asks: &Asks) -> Result<(String, Opening)> {
        let agent = self.user_agent.as_deref().unwrap_or_default().chars().take(300).collect();
        Opening::prepare(asks, agent, Clock.now())
    }

    fn whose(&self, asks: &Asks) -> Whose {
        asks.account.as_ref().map_or_else(|| Whose::Address(self.address()), |me| Whose::Account(me.id))
    }
}

impl Server {
    pub(super) fn fresh(&self, me: &SignedIn, site: &str, now: Time) -> Result<()> {
        let session = me.session()?;
        let sites = passkeys::sites(Some(site), None);
        if sites.is_empty() {
            return Err(unavailable());
        }
        if session.verified_at.0 >= now.0 - FRESH {
            return Ok(());
        }
        let shows = self.db.read(|tx| credentials::shows(tx, me.id, &sites, None))?;
        credentials::prove(session, shows, None)
    }

    pub(super) async fn login(&self, asks: &Asks, op: Row, input: Value, request: &Request) -> Result<Value> {
        let now = Clock.now();
        let site = passkeys::sites(Some(&request.site), None).pop().ok_or_else(unavailable)?;
        match op.id {
            "server.info" => {
                input::read::<Nothing>(input)?;
                json(ServerInfo {
                    version: VERSION.into(),
                    needs_setup: !self.db.read(store::has_accounts)?,
                    open_url: None,
                    provider: None,
                    demo: None,
                })
            }
            "setup.start" => {
                let StartSetup { token, workspace_name, workspace_address, name, handle } = input::read(input)?;
                let Wanted { workspace_name, address, name, handle } =
                    Wanted::of(&workspace_name, &workspace_address, &name, &handle)?;
                let token = secrets::hash(&token);
                self.db.read(|tx| self.keys.check_setup(tx, token))?;
                let uid = secrets::uid()?;
                let (options, made) = passkeys::ask_for_new(&site, &uid, &handle, &name, Vec::new())?;
                let what = What::Setup { workspace_name, address, token, person: Person { uid, handle, name, made } };
                let attempt = self.attempts.add(request.whose(asks), &site, what, now)?;
                json(Start { attempt, options })
            }
            "setup.finish" => self.setup(asks, request, &site, input::read(input)?).await,
            "auth.start" => {
                input::read::<Nothing>(input)?;
                let (options, state) = passkeys::ask_for_one(&site)?;
                let attempt = self.attempts.add(request.whose(asks), &site, What::SignIn(state), now)?;
                json(Start { attempt, options })
            }
            "auth.finish" => {
                let Finish { attempt, credential } = input::read(input)?;
                passkeys::check_size(&credential)?;
                let What::SignIn(state) = self.attempts.take(&attempt, &site, now)? else {
                    return Err(passkeys::too_late());
                };
                let shown = self.db.read(session::lookup_passkey(site, credential, None)?)?.verify(state)?;
                let (secret, opening) = request.opening(asks)?;
                let account = self.db.write(
                    |tx, out| {
                        let me = shown.open(tx, out, &opening, now)?.ok_or_else(passkeys::unknown)?;
                        store::account(tx, me.id)
                    },
                    |_| {},
                )?;
                let _ = self.cookie.set(secret);
                json(account)
            }
            "auth.use_link" => {
                let UseSignInLink { token } = input::read(input)?;
                let (secret, opening) = request.opening(asks)?;
                let account = self.db.write(
                    |tx, out| {
                        let id = self.keys.use_link(tx, out, secrets::hash(&token), now)?;
                        opening.open(tx, out, id, None)?;
                        store::account(tx, id)
                    },
                    |_| {},
                )?;
                let _ = self.cookie.set(secret);
                json(account)
            }
            "auth.list_sessions" => {
                input::read::<Nothing>(input)?;
                let me = asks.account()?;
                json(self.db.read(|tx| session::list(tx, me, now))?)
            }
            "account.sign_in_link" => {
                let which: MakeSignInLink = input::read(input)?;
                let actor = asks.actor(op.id, op.noting().ok_or_else(unavailable)?, None)?;
                let make = credentials::make_link(asks.account()?.clone(), which.account, &site, actor, false, now)?;
                json(self.db.write(make, |_| {})?)
            }
            "auth.revoke_session" => {
                let which: RevokeSession = input::read(input)?;
                let me = asks.account()?;
                if self.db.write(|tx, out| session::revoke(tx, out, me, which.session_id, now), |_| {})? {
                    let _ = self.cookie.set(String::new());
                }
                json(Done {})
            }
            "passkey.list" => {
                input::read::<Nothing>(input)?;
                let me = asks.account()?;
                json(self.db.read(|tx| credentials::list(tx, me, Some(site.host())))?)
            }
            "passkey.start" => {
                input::read::<Nothing>(input)?;
                let me = asks.account()?;
                let (account, have) = self.db.read(|tx| {
                    credentials::room(tx, me)?;
                    Ok((store::account(tx, me.id)?, store::credential_ids(tx, me.id, site.host())?))
                })?;
                let (options, made) = passkeys::ask_for_new(&site, &me.uid, &account.handle, &account.name, have)?;
                let what = What::Another { session: me.session()?.id, made };
                let attempt = self.attempts.add(request.whose(asks), &site, what, now)?;
                json(Start { attempt, options })
            }
            "passkey.finish" => {
                let me = asks.account()?;
                let input: KeepPasskey = input::read(input)?;
                if input.secret.is_some() {
                    return Err(passkeys::too_late());
                }
                let name = text::name(&input.name).map_err(|e| e.at("name"))?;
                passkeys::check_size(&input.credential)?;
                let made = match self.attempts.take(&input.attempt, &site, now)? {
                    What::Another { session, made } if Some(session) == me.session_id() => made,
                    _ => return Err(passkeys::too_late()),
                };
                let new = passkeys::new_one(&site, &made, input.credential, name)?;
                let (secret, opening) = request.opening(asks)?;
                let key = self.db.write(|tx, out| credentials::add(tx, out, me, &new, &opening, now), |_| {})?;
                let _ = self.cookie.set(secret);
                json(key)
            }
            "passkey.update" => {
                let me = asks.account()?;
                let input: UpdatePasskey = input::read(input)?;
                let name = text::name(&input.name).map_err(|e| e.at("name"))?;
                json(self.db.write(
                    |tx, _| credentials::rename(tx, me, Some(site.host()), input.passkey_id, &name, now),
                    |_| {},
                )?)
            }
            "passkey.delete" => {
                let me = asks.account()?;
                let input: DeletePasskey = input::read(input)?;
                json(self.db.write(
                    |tx, out| credentials::remove(tx, out, me, Some(site.host()), input.passkey_id, now),
                    |_| {},
                )?)
            }
            "auth.logout" => {
                input::read::<Nothing>(input)?;
                let me = asks.account()?;
                if self.db.write(|tx, out| session::logout(tx, out, me), |_| {})? {
                    let _ = self.cookie.set(String::new());
                }
                json(Done {})
            }
            _ => Err(unavailable()),
        }
    }

    async fn setup(&self, asks: &Asks, request: &Request, site: &Site, input: FinishPasskey) -> Result<Value> {
        let now = Clock.now();
        let called = text::name(&input.name).map_err(|e| e.at("name"))?;
        passkeys::check_size(&input.credential)?;
        let What::Setup { workspace_name, address, token, person } = self.attempts.take(&input.attempt, site, now)?
        else {
            return Err(passkeys::too_late());
        };
        let Person { uid, handle, name, made } = person;
        let new = passkeys::new_one(site, &made, input.credential, called)?;
        let (secret, opening) = request.opening(asks)?;
        let (account, pending) = self.db.write(
            |tx, out| {
                self.keys.check_setup(tx, token)?;
                let way = Way::Passkey(Box::new(new));
                let account = session::add_person(tx, out, (uid, &handle, &name), true, &way, &opening)?;
                self.keys.finish_setup(tx, out, account.id, now)?;
                let pending = lifecycle::reserve(tx, account.id, &workspace_name, &address, now, None)?;
                Ok((account, pending))
            },
            |_| {},
        )?;
        // If a remote reply is lost, the account and reservation stand. The alarm can finish it.
        let _ = self.cookie.set(secret);
        self.sync(&pending).await?;
        let workspace =
            self.call::<Option<MyWorkspace>>(&pending.key, Command::Mine(uid)).await?.ok_or_else(unavailable)?;
        json(SetupDone { account, workspace })
    }
}
