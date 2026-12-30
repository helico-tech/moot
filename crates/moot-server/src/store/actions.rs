//! Who did what. The write keeps only ids and fixed words. The read supplies today's names and visibility.

use moot_api::{Action, ApiError, ErrorCode, LinkMade, Noting, Time, UserRef};

use super::{OptionalExtension, Out, QueryResult, Result, Row, Transaction, bind::params};
#[cfg(any(not(target_arch = "wasm32"), feature = "worker-checks"))]
use crate::log::event;
use crate::{text, time};

/// Supplied by the operation table and the request, also when a person presses Allow.
#[derive(Debug, Clone, Copy)]
pub struct Actor {
    pub(crate) op: &'static str,
    pub(crate) noting: Noting,
    pub(crate) by: i64,
    pub(crate) token: Option<i64>,
    pub(crate) asked_by: Option<i64>,
    pub(crate) server: bool,
}

#[derive(Debug)]
pub struct Change {
    actor: Option<Actor>,
    op: &'static str,
    on: &'static str,
    id: Option<i64>,
    owner: Option<i64>,
    channel: Option<i64>,
    role: Option<&'static str>,
}

impl Actor {
    pub(crate) fn on_server(self) -> Change {
        Change { actor: Some(self), op: self.op, on: "server", id: None, owner: None, channel: None, role: None }
    }

    pub(crate) fn on(self, on: &'static str, id: i64) -> Change {
        Change { actor: Some(self), op: self.op, on, id: Some(id), owner: None, channel: None, role: None }
    }
}

impl Change {
    pub(crate) fn of(mut self, owner: i64) -> Self {
        self.owner = Some(owner);
        self
    }

    pub(crate) fn in_channel(mut self, channel: i64) -> Self {
        self.channel = Some(channel);
        self
    }

    pub(crate) fn role(mut self, role: &'static str) -> Self {
        self.role = Some(role);
        self
    }

    pub(super) fn write(&self, tx: &Transaction, at: Time) -> Result<()> {
        let by = self.actor.map(|a| a.by);
        let token = self.actor.and_then(|a| a.token);
        let asked_by = self.actor.and_then(|a| a.asked_by);
        let key = if by.is_none() {
            "command"
        } else if token.is_some() {
            "token"
        } else {
            "session"
        };
        tx.execute(
            "INSERT INTO actions (time, by_id, key, token_id, asked_by, op, \"on\", target_id, owner_id, channel_id, role)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![at.0, by, key, token, asked_by, self.op, self.on, self.id, self.owner, self.channel, self.role],
        )?;
        Ok(())
    }

    pub(super) fn is_server(&self) -> bool {
        // An operator has no signed-in actor. Only the server accepts operator actions.
        self.actor.is_none_or(|a| a.server)
    }

    #[cfg(any(not(target_arch = "wasm32"), feature = "worker-checks"))]
    pub(super) fn server_action(self) -> Option<event::action::done> {
        self.is_server().then(|| {
            let by = self.actor.map(|a| a.by);
            let token = self.actor.and_then(|a| a.token.or(a.asked_by));
            event::action::done { op: self.op, by, token, on: self.on, id: self.id }
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn committed(self) {
        if self.actor.is_some()
            && let Some(action) = self.server_action()
        {
            action.log();
        }
    }
}

// Match each database's partial index on pending commands. SQLite does not match `logged = FALSE` to `logged = 0`.
#[cfg(not(target_arch = "wasm32"))]
fn pending_links(tx: &Transaction) -> &'static str {
    if tx.is_postgres() { "key = 'command' AND NOT logged" } else { "key = 'command' AND logged = 0" }
}

/// The command cannot share the server's rotating log. Only the server drains these committed actions.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn log_links(accounts: &std::sync::Arc<super::Store>) -> Result<()> {
    loop {
        let pending = accounts
            .read(|tx| {
                let sql =
                    format!("SELECT seq, target_id FROM actions WHERE {} ORDER BY seq LIMIT 100", pending_links(tx));
                let mut query = tx.prepare_cached(&sql)?;
                let rows = query.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?)))?;
                Ok(rows.collect::<QueryResult<Vec<_>>>()?)
            })
            .await?;
        let Some(&(last, _)) = pending.last() else { return Ok(()) };
        for &(_, id) in &pending {
            let (op, on) = link_target(id);
            event::action::done { op, by: None, token: None, on, id }.log();
        }
        accounts
            .write(move |tx, _| {
                let sql = format!("UPDATE actions SET logged = TRUE WHERE {} AND seq <= ?1", pending_links(tx));
                tx.execute(&sql, [last])?;
                Ok(())
            })
            .await?;
        if pending.len() < 100 {
            return Ok(());
        }
    }
}

fn link_target(account: Option<i64>) -> (&'static str, &'static str) {
    if account.is_some() { ("sign-in-link", "account") } else { ("setup-link", "server") }
}

impl Out {
    pub(crate) fn note(&mut self, change: Change) {
        if let Some(actor) = change.actor
            && actor.noting == Noting::ForOthers
            && change.owner == Some(actor.by)
        {
            return;
        }
        self.action = Some(change);
    }

    pub(crate) fn setup(&mut self, by: i64) {
        let actor = Actor { op: "setup.finish", by, noting: Noting::Always, server: true, token: None, asked_by: None };
        self.note(actor.on("account", by));
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn rescue(&mut self, account: i64) {
        self.note(Change {
            actor: None,
            op: "rescue",
            on: "account",
            id: Some(account),
            owner: Some(account),
            channel: None,
            role: None,
        });
    }

    /// A link made by the operator, without an account.
    pub fn command_link(&mut self, account: Option<i64>) {
        let (op, on) = link_target(account);
        self.note(Change { actor: None, op, on, id: account, owner: account, channel: None, role: None });
    }
}

const KEPT: i64 = 365 * time::DAY;

/// Also checked on reads: after a restart the first clean-up may still be an hour away.
fn oldest(now: Time) -> i64 {
    now.0 - KEPT
}

#[cfg(target_arch = "wasm32")]
pub(super) fn remove_old_actions(tx: &Transaction, now: Time, batch: i64) -> Result<()> {
    tx.execute(
        "DELETE FROM actions WHERE seq IN (SELECT seq FROM actions WHERE time < ?1 ORDER BY time LIMIT ?2)",
        [oldest(now), batch],
    )?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(super) fn next_expiry(tx: &Transaction) -> Result<Option<Time>> {
    let first: Option<i64> = tx.query_row("SELECT min(time) FROM actions", [], |r| r.get(0))?;
    // The exact anniversary is still visible.
    Ok(first.map(|at| Time(at + KEPT + 1)))
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn remove_old_actions(tx: &Transaction, now: Time) -> Result<()> {
    tx.execute("DELETE FROM actions WHERE time < ?1", [oldest(now)])?;
    Ok(())
}

pub fn links_made(tx: &Transaction, account: i64, now: Time) -> Result<Vec<LinkMade>> {
    // Match each host's partial index on link actions.
    let ops = if cfg!(target_arch = "wasm32") {
        "'account.sign_in_link', 'sign-in-link', 'rescue'"
    } else {
        "'account.sign_in_link', 'sign-in-link'"
    };
    let sql = format!(
        "SELECT a.time, a.by_id, p.name FROM actions a LEFT JOIN accounts p ON p.id = a.by_id
         WHERE a.target_id = ?1 AND a.time >= ?2 AND a.op IN ({ops}) ORDER BY a.seq DESC"
    );
    let mut list = tx.prepare_cached(&sql)?;
    let link = |row: &Row| Ok(LinkMade { at: Time(row.get(0)?), by_id: row.get(1)?, by_name: row.get(2)? });
    Ok(list.query_map([account, oldest(now)], link)?.collect::<QueryResult<_>>()?)
}

// A caller can supply a cursor or numeric reference larger than a safe JavaScript number.
// Bind its validated decimal form on the Worker and cast the parameter, not the indexed column.
#[cfg(target_arch = "wasm32")]
fn bound_id(id: Option<i64>) -> Option<String> {
    id.map(|n| n.to_string())
}

#[cfg(not(target_arch = "wasm32"))]
fn bound_id(id: Option<i64>) -> Option<i64> {
    id
}

/// `viewer` is a workspace user. None means the server, where there are no channels.
pub fn actions(
    tx: &Transaction,
    viewer: Option<i64>,
    user: Option<UserRef>,
    before: i64,
    most: u32,
    now: Time,
) -> Result<Vec<Action>> {
    let (people, names, joins) = if viewer.is_some() {
        (
            "users",
            "NULL, c.kind, c.name",
            "LEFT JOIN channels c ON c.id = a.channel_id AND (c.kind = 'public' OR EXISTS
            (SELECT 1 FROM members m WHERE m.channel_id = c.id AND m.user_id = ?4))",
        )
    } else {
        (
            "accounts",
            "w.name, NULL, NULL",
            "LEFT JOIN workspaces w ON w.id = a.target_id AND a.\"on\" = 'workspace' AND CAST(?4 AS BIGINT) IS NULL",
        )
    };
    let by: Option<i64> = if let Some(user) = user {
        let (id, handle) = match user {
            UserRef::Id(id) => (Some(id), None),
            UserRef::Handle(s) => (super::id_in(&s), text::handle(&s).ok()),
        };
        let sql = format!("SELECT id FROM {people} WHERE id = CAST(?1 AS BIGINT) OR handle = ?2");
        let id = tx.query_row(&sql, params![bound_id(id), handle], |r| r.get(0)).optional()?;
        Some(id.ok_or_else(|| {
            let missing = ApiError::new(ErrorCode::NotFound, "That person doesn’t exist.");
            if viewer.is_some() { missing } else { missing.at("user") }
        })?)
    } else {
        None
    };
    let filter = if by.is_some() { "a.by_id = ?3" } else { "CAST(?3 AS BIGINT) IS NULL" };
    let sql = format!(
        "SELECT a.seq, a.time, a.op, a.by_id, a.key, a.token_id, a.asked_by, a.\"on\", a.target_id, a.channel_id, a.role,
                p.name, target.name, t.name, {names}
         FROM actions a LEFT JOIN {people} p ON p.id = a.by_id
         LEFT JOIN {people} target ON target.id = a.owner_id
         LEFT JOIN tokens t ON t.id = coalesce(a.token_id, a.asked_by) {joins}
         WHERE a.seq < coalesce(CAST(?1 AS BIGINT), 9223372036854775807) AND a.time >= ?5 AND {filter}
         ORDER BY a.seq DESC LIMIT ?2"
    );
    let mut list = tx.prepare_cached(&sql)?;
    let before = bound_id((before != 0).then_some(before));
    Ok(list.query_map(params![before, most, by, viewer, oldest(now)], read)?.collect::<QueryResult<_>>()?)
}

fn read(row: &Row) -> QueryResult<Action> {
    let mut action = Action {
        id: row.get(0)?,
        at: Time(row.get(1)?),
        op: row.get(2)?,
        by_id: row.get(3)?,
        key: row.get(4)?,
        token_id: row.get(5)?,
        asked_by_token_id: row.get(6)?,
        on: row.get(7)?,
        target_id: row.get(8)?,
        channel_id: row.get(9)?,
        role: row.get(10)?,
        sentence: String::new(),
    };
    let name = |i| row.optional_text(i).map(|value| value.as_deref().map(text::quoted));
    let by = name(11)?.unwrap_or_else(|| "Someone on the server’s command line".into());
    let mut who = name(12)?.unwrap_or_default();
    let token = action
        .token_id
        .or(action.asked_by_token_id)
        .map(|id| -> QueryResult<_> {
            let name = name(13)?.unwrap_or_else(|| id.to_string());
            Ok(if action.token_id.is_some() {
                format!(", with the token {name}")
            } else {
                format!(", after pressing Allow for the token {name}")
            })
        })
        .transpose()?
        .unwrap_or_default();
    let id = action.target_id.unwrap_or_default();
    let workspace = name(14)?.unwrap_or_else(|| format!("workspace {id}"));
    let channel = match (action.channel_id, row.optional_text(15)?.as_deref()) {
        (None, _) => String::new(),
        (Some(_), None) => {
            action.channel_id = None;
            action.target_id = None;
            who = "someone".into();
            "a private channel".into()
        }
        (_, Some("dm")) => "a direct message".into(),
        _ => format!("#{}", row.text(16)?),
    };
    let what = match action.op.as_str() {
        "setup-link" => "made a setup link".into(),
        "rescue" => format!("recovered access to {who}’s account"),
        "setup.finish" => "set up this server".into(),
        "account.sign_in_link" | "sign-in-link" => format!("made a sign-in link for {who}"),
        "account.set_admin" if action.role.as_deref() == Some("server_admin") => format!("made {who} a server admin"),
        "account.set_admin" => format!("took away {who}’s server admin rights"),
        "workspace.create" => format!("created {workspace}"),
        "workspace.delete" => format!("deleted {workspace}"),
        "workspace.restore" => format!("restored {workspace}"),
        "workspace.update" => "renamed this workspace".into(),
        "user.create_bot" => format!("created the bot {who}"),
        "user.update" => format!("changed the profile of {who}"),
        "user.set_role" => format!("changed the role of {who} to {}", action.role.as_deref().unwrap_or_default()),
        "user.deactivate" => format!("deactivated {who}"),
        "user.reactivate" => format!("reactivated {who}"),
        "channel.remove_member" => format!("took {who} out of {channel}"),
        "channel.archive" => format!("archived {channel}"),
        "channel.unarchive" => format!("restored {channel}"),
        "invite.create" => format!("created invite {id}"),
        "invite.revoke" => format!("revoked invite {id}"),
        "webhook.create" => "created a webhook".into(),
        "webhook.delete" => "deleted a webhook".into(),
        "token.create" => format!("created token {id} for {who}"),
        "token.revoke" => format!("revoked token {id} for {who}"),
        "message.delete" => format!("deleted a message in {channel}"),
        "file.delete" => format!("deleted a file in {channel}"),
        _ => action.op.clone(),
    };
    action.sentence = format!("{by} {what}{token}.");
    Ok(action)
}
