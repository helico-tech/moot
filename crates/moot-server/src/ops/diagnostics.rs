//! Problems are read from memory. Logging more must work even when no more rows fit on disk.

use moot_api::{ApiError, List, ListProblems, LogLevels, Problem, SetLog};
use tokio::sync::Mutex;

use super::{Cx, Page, account::still_admin, invalid};
use crate::log::{self, Levels, event};
use crate::settings::{Slow, Value};
use crate::{Server, auth, store};

/// The same problems as on the first page, for the status file.
pub(crate) fn recent() -> Vec<Problem> {
    log::problems().into_iter().take(20).map(Problem::from).collect()
}

pub async fn list_problems(server: &Server, cx: &Cx, input: ListProblems) -> Result<List<Problem>, ApiError> {
    let (me, clock) = (cx.account()?.clone(), server.clock.clone());
    let page = Page::of(input.limit, input.cursor.as_deref())?;
    let problems = server
        .accounts
        .read(move |tx| {
            still_admin(tx, &me, clock.now())?;
            Ok(log::problems())
        })
        .await?;
    let items = problems
        .into_iter()
        .filter(|one| page.after == 0 || one.seq < page.after)
        .filter(|one| input.request.is_none_or(|number| one.requests.contains(&number)))
        .take(page.most() as usize)
        .collect();
    let List { items, count, limit, truncated, next_cursor } = page.list(items, |one| one.seq);
    Ok(List { items: items.into_iter().map(Problem::from).collect(), count, limit, truncated, next_cursor })
}

fn minutes(input: &SetLog) -> Result<i64, ApiError> {
    if input.log.is_none() && input.slow.is_none() {
        return match input.r#for {
            None => Ok(0),
            Some(_) => Err(invalid("Give a level or a time for slow requests too.").at("for")),
        };
    }
    let Some(text) = &input.r#for else { return Ok(15) };
    let text = text.trim().to_ascii_lowercase();
    let number = |suffix| text.strip_suffix(suffix)?.trim_end().parse::<u32>().ok().map(i64::from);
    number('m')
        .or_else(|| number('h').map(|n| n * 60))
        .filter(|n| (1..=1440).contains(n))
        .ok_or_else(|| invalid("Write a time from 1m to 24h, like 30m or 2h.").at("for"))
}

pub async fn set_log(server: &Server, cx: &Cx, input: SetLog, actor: store::Actor) -> Result<LogLevels, ApiError> {
    let minutes = minutes(&input)?;
    let levels =
        input.log.as_deref().map(Levels::extra).transpose().map_err(|why| invalid(format!("{why}.")).at("log"))?;
    let slow = input
        .slow
        .as_deref()
        .map(Slow::read)
        .transpose()
        .map_err(|why| invalid(format!("For slow, {why}.")).at("slow"))?
        .and_then(|slow| slow.0);
    let (accounts, me, clock) = (server.accounts.clone(), cx.account()?.clone(), server.clock.clone());
    auth::to_the_end(async move {
        // Two changes must reach memory in the same order as the actions, even if a caller goes away.
        static TURN: Mutex<()> = Mutex::const_new(());
        let _turn = TURN.lock().await;
        let (by, when) = (me.clone(), clock.clone());
        let written = accounts
            .write(move |tx, out| {
                still_admin(tx, &by, when.now())?;
                out.note(actor.on_server());
                Ok(())
            })
            .await;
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
        let effective = log::change(&clock, me.id, levels, slow, minutes);
        event::server::log_changed { account: me.id, minutes, action }.log();
        Ok(effective)
    })
    .await
}
