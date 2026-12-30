//! Problems are read from memory. Logging more must work even when no more rows fit on disk.

use moot_api::{ApiError, List, ListProblems, LogLevels, Problem, SetLog};

use super::{Cx, account::still_admin};
use crate::log::{self, event};
use crate::{LogChange, ProblemPage, Server, auth, store};

/// The same problems as on the first page, for the status file.
pub(crate) fn recent() -> Vec<Problem> {
    log::problems().into_iter().take(20).map(Problem::from).collect()
}

pub async fn list_problems(server: &Server, cx: &Cx, input: ListProblems) -> Result<List<Problem>, ApiError> {
    let (me, clock) = (cx.account()?.clone(), server.clock.clone());
    let page = ProblemPage::of(input)?;
    Ok(server
        .accounts
        .read(move |tx| {
            page.server(tx, &me, clock.now(), || {
                Ok(log::problems().into_iter().map(|one| (one.seq, Problem::from(one))).collect())
            })
        })
        .await?)
}

pub async fn set_log(server: &Server, cx: &Cx, input: SetLog, actor: store::Actor) -> Result<LogLevels, ApiError> {
    let change = LogChange::of(&input)?;
    let minutes = change.minutes;
    let (accounts, me, clock) = (server.accounts.clone(), cx.account()?.clone(), server.clock.clone());
    auth::to_the_end(async move {
        // Two changes must reach memory in the same order as the actions, even if a caller goes away.
        let _turn = log::change_turn().await;
        let (by, when) = (me.clone(), clock.clone());
        let written = accounts.write(move |tx, out| LogChange::note(tx, out, &by, actor, when.now())).await;
        let action = match written {
            Ok(()) => None,
            Err(e) if e.is_full() => {
                // Even opening the write transaction may have failed, before the check above.
                let (by, when) = (me.clone(), clock.clone());
                accounts.read(move |tx| still_admin(tx, &by, when.now())).await?;
                Some("missing")
            }
            Err(e) => return Err(e.into()),
        };
        let effective = log::change(&clock, me.id, change.extra, minutes);
        event::server::log_changed { account: me.id, minutes, action }.log();
        Ok(effective)
    })
    .await
}
