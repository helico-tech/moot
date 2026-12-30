//! Writes which need one check or a repair marker on Server after Workspace admission.
use super::{CallResult, Database, Principal};
use crate::server::unavailable;
use moot_api::{ApiError, Time};
use moot_server::{
    access,
    identity::Caller,
    input, membership, row,
    store::{self, lifecycle::Key},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize)]
pub enum Change {
    Rename(String),
    CreateBot(membership::Bot),
}

#[derive(Serialize, Deserialize)]
pub struct Pending {
    pub change: Change,
    user: i64,
    token: Option<i64>,
    page: Option<Box<str>>,
}

impl Pending {
    pub(super) fn prepare(op: &str, caller: &Caller, fields: Value) -> Result<CallResult, ApiError> {
        let change = match op {
            "workspace.update" => Change::Rename(membership::workspace_name(input::read(fields)?)?),
            "user.create_bot" => Change::CreateBot(membership::Bot::new(input::read(fields)?)?),
            _ => return Err(unavailable()),
        };
        Ok(CallResult::Directory(Self { change, user: caller.id, token: caller.token(), page: caller.page.clone() }))
    }

    pub fn operation(&self) -> &'static str {
        match self.change {
            Change::Rename(_) => "workspace.update",
            Change::CreateBot(_) => "user.create_bot",
        }
    }

    pub(super) fn commit(
        self,
        db: &Database,
        key: &Key,
        principal: Principal,
        of_an_account: bool,
        now: Time,
    ) -> Result<Value, ApiError> {
        let row = row::find(self.operation()).ok_or_else(unavailable)?;
        let mut touch = None;
        let result = db.0.write(
            |tx, out| {
                let asks = principal.identify(tx, key, self.page.as_deref(), now)?;
                let caller = asks.caller()?;
                if caller.id != self.user || caller.token() != self.token {
                    return Err(unavailable().into());
                }
                touch = Some(caller.clone());
                access::admit(&asks, row.who)?;
                access::key_opens(&asks, &row, None)?;
                let actor = asks.actor(row.id, row.noting().ok_or_else(unavailable)?, None)?;
                Ok(match self.change {
                    Change::Rename(name) => serde_json::to_value(membership::rename(tx, out, name, actor)?)?,
                    Change::CreateBot(bot) => {
                        let make = |tx: &store::Transaction, _: &mut store::Out| tx.charge_makes(caller, now);
                        serde_json::to_value(bot.create(tx, out, of_an_account, actor, now, make)?)?
                    }
                })
            },
            |_| {},
        );
        if let Some(caller) = touch {
            db.touch_token(&caller, now);
        }
        Ok(result?)
    }
}
