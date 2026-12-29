use moot_api::{ApiError, Boot, Done, Nothing, ReportFailure};

use super::{Cx, invalid};
use crate::log::{Own, event};
use crate::{App, Server, VERSION, store, text};

pub async fn boot(app: &App, cx: &Cx, _: Nothing) -> Result<Boot, ApiError> {
    let (me, max_upload) = (cx.caller()?.id, app.upload_limit());
    let active_user_ids = app.active();
    // In one transaction: whatever is not in here has a later `seq`, and comes on the stream.
    let boot = app.store.read(move |tx| {
        Ok(Boot {
            me: store::me(tx, me)?,
            workspace: store::workspace(tx)?,
            users: store::users(tx, 0, u32::MAX)?,
            channels: store::channels_of(tx, me)?,
            active_user_ids,
            seq: store::newest_seq(tx)?,
            version: VERSION.into(),
            max_message: text::MAX_MESSAGE as u32,
            max_upload,
        })
    });
    Ok(boot.await?)
}

/// Only the words of the lists themselves can go into the log.
fn known(list: &'static [&str], word: &str) -> Option<&'static str> {
    list.iter().copied().find(|&one| one == word)
}

fn location(server: &Server, at: &str) -> Option<Own> {
    let (path, column) = at.rsplit_once(':')?;
    let (file, line) = path.rsplit_once(':')?;
    Some(Own::asset((server.asset)(file)?, line.parse().ok()?, column.parse().ok()?))
}

/// A server page has no workspace stream, and an old tab may not have reconnected yet.
fn older_build(server: &Server, build: &str) -> Result<bool, ApiError> {
    let hash = build.strip_prefix("/assets/index-").and_then(|name| name.strip_suffix(".js"));
    if !hash.is_some_and(|hash| {
        hash.len() == 8 && hash.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    }) {
        return Err(invalid("Unknown web app build.").at("build"));
    }
    Ok((server.asset)(build).is_none())
}

pub async fn report(server: &Server, cx: &Cx, input: ReportFailure) -> Result<Done, ApiError> {
    const ERRORS: &[&str] = &[
        "Error",
        "AggregateError",
        "EvalError",
        "RangeError",
        "ReferenceError",
        "SyntaxError",
        "TypeError",
        "URIError",
    ];
    let me = cx.account()?;
    me.session()?;
    let kind = known(ReportFailure::KINDS, &input.kind).ok_or_else(|| invalid("Unknown kind.").at("kind"))?;
    let page = known(ReportFailure::PAGES, &input.page).ok_or_else(|| invalid("Unknown page.").at("page"))?;
    let version =
        known(ReportFailure::VERSIONS, &input.version).ok_or_else(|| invalid("Unknown version.").at("version"))?;
    let error = known(ERRORS, &input.error).unwrap_or("other");
    let (version, at) = match input.build.as_deref() {
        // Never trust a location from a build we cannot check, even if the filename looks familiar.
        Some(build) if older_build(server, build)? => ("older", None),
        _ => {
            let at = input
                .location
                .as_deref()
                .map(|at| {
                    location(server, at).ok_or_else(|| invalid("Unknown location in the web app.").at("location"))
                })
                .transpose()?;
            (version, at)
        }
    };
    if input.request.is_some() && kind != "answer" {
        return Err(invalid("Only an unreadable answer has a request number.").at("request"));
    }
    if server.limits {
        server.buckets.check_report(me.id, &server.clock)?;
    }
    event::app::failed { kind, page, error, at, version, answer_request: input.request }.log();
    Ok(Done {})
}
