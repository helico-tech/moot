//! `moot serve --demo`: a made-up team, to look at moot with. Nothing is random and nothing leaves the server.

use std::net::Ipv4Addr;

use moot_api::{ChannelKind, Role, Time, UserKind, UserRef};
use serde_json::{Value, json};

use crate::auth::{Browser, Caller, Key};
use crate::ops::{self, Cx};
use crate::store::{self, NewUser, Result};
use crate::{App, Clock};

/// The hash of `demo-team`, for all of them. It is no secret, and making it at each start would take time.
const PASSWORD: &str =
    "$argon2id$v=19$m=19456,t=2,p=1$tnqkM8AytjJL64k4KeGIkw$7WmrJt4miDLpFdr6ElfjB95xw/MnDgpEEhigSzdS6H8";

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
/// When the team started, before now.
const TEAM_AGE: i64 = 300 * DAY;

/// Fills an empty store. The people and `#general` are written straight into it, and everything they do comes from calling
/// operations.
pub async fn fill(app: &App) -> Result<()> {
    let now = app.clock.now();
    let start = Time(now.0 - TEAM_AGE);
    let people = app.store.write(move |tx, _| {
        let add = |handle, name, role| {
            let person = NewUser { kind: UserKind::Human, handle, name, role, password_hash: Some(PASSWORD) };
            store::add_user(tx, &person, start)
        };
        let mia = add("mia", "Mia Larsen", Role::Owner)?;
        add("tom", "Tom Becker", Role::Admin)?;
        let priya = add("priya", "Priya Nair", Role::Member)?;
        store::set_status(tx, priya, "At the workshop")?;
        add("jonas", "Jonas Weber", Role::Member)?;
        add("aiko", "Aiko Tanaka 田中愛子", Role::Member)?;
        add("sam", "Sam O'Neill", Role::Member)?;
        add("lucia", "Lucía Fernández", Role::Member)?;
        add("omar", "عمر حداد", Role::Member)?;
        add("lee", "Lee", Role::Member)?;
        add("maximiliane-hohenberg", "Maximiliane von Hohenberg-Lichtenstein", Role::Member)?;
        let noor = add("noor", "Noor de Vries", Role::Member)?;
        store::deactivate(tx, noor, now)?;
        let bot = NewUser {
            kind: UserKind::Bot,
            handle: "workshop-bot",
            name: "Workshop bot",
            role: Role::Member,
            password_hash: None,
        };
        store::add_user(tx, &bot, start)?;

        let general = store::add_channel(tx, ChannelKind::Public, "general", mia, start)?;
        store::name_workspace(tx, "Harbour Bikes", general)?;
        for user in store::users(tx, 0, u32::MAX)? {
            store::add_member(tx, general, user.id, start)?;
        }
        Ok(())
    });
    people.await?;

    did(app, DAY, "tom", "invite.create", json!({})).await?;
    did(app, 3 * HOUR, "priya", "invite.create", json!({"days": 1, "max_uses": 1})).await?;
    Ok(())
}

/// One of them called this operation, so long ago.
async fn did(app: &App, ago: i64, handle: &str, op: &str, input: Value) -> Result<Value> {
    let then = Time(app.clock.now().0 - ago);
    let app = App { clock: Clock::stopped_at(then), limits: false, ..app.clone() };
    let who = UserRef::Handle(handle.into());
    let user = app.store.read(move |tx| store::user(tx, &who)).await?;
    let mut browser = Browser::default();
    browser.address = Some("http://localhost".into());
    let caller = Some(Caller { id: user.id, role: user.role, key: Key::Session(0), used_at: Some(then) });
    let cx = Cx { caller, address: Ipv4Addr::LOCALHOST.into(), browser };
    let row = ops::find(op).ok_or_else(|| store::Error::Other(format!("there is no {op}")))?;
    Ok(ops::call(&app, &cx, row, Ok(input)).await?)
}
