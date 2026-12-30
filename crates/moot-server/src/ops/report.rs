//! A browser failure is turned into a typed log event before leaving the handler.
use moot_api::{ApiError, ReportFailure};

use crate::identity::SignedIn;
use crate::input::invalid;
use crate::log::{Own, event};

/// The exact path from this build of the app, never the text from the request.
type Asset = fn(&str) -> Option<&'static str>;

/// Only the words of the lists themselves can go into the log.
fn known(list: &'static [&str], word: &str) -> Option<&'static str> {
    list.iter().copied().find(|&one| one == word)
}

pub(crate) fn position(at: &str) -> Option<(&str, u32, u32)> {
    let (path, column) = at.rsplit_once(':')?;
    let (file, line) = path.rsplit_once(':')?;
    Some((file, line.parse().ok()?, column.parse().ok()?))
}

fn location(asset: Asset, at: &str) -> Option<Own> {
    let (file, line, column) = position(at)?;
    Some(Own::asset(asset(file)?, line, column))
}

/// The entry script name produced by the UI build. Its shape alone never proves it is one of ours.
pub fn entry(build: &str) -> bool {
    let hash = build.strip_prefix("/assets/index-").and_then(|name| name.strip_suffix(".js"));
    hash.is_some_and(|hash| {
        hash.len() == 8 && hash.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    })
}

/// A server page has no workspace stream, and an old tab may not have reconnected yet.
fn older_build(asset: Asset, build: &str) -> Result<bool, ApiError> {
    if !entry(build) {
        return Err(invalid("Unknown web app build.").at("build"));
    }
    Ok(asset(build).is_none())
}

/// Only a browser may report. Charge its account only after every field has been checked.
pub fn checked(me: &SignedIn, input: ReportFailure, asset: Asset) -> Result<event::app::failed, ApiError> {
    me.session()?;
    fields(input, asset)
}

pub(crate) fn fields(input: ReportFailure, asset: Asset) -> Result<event::app::failed, ApiError> {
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
    let kind = known(ReportFailure::KINDS, &input.kind).ok_or_else(|| invalid("Unknown kind.").at("kind"))?;
    let page = known(ReportFailure::PAGES, &input.page).ok_or_else(|| invalid("Unknown page.").at("page"))?;
    let version =
        known(ReportFailure::VERSIONS, &input.version).ok_or_else(|| invalid("Unknown version.").at("version"))?;
    let error = known(ERRORS, &input.error).unwrap_or("other");
    let (version, at) = match input.build.as_deref() {
        // Never trust a location from a build we cannot check, even if the filename looks familiar.
        Some(build) if older_build(asset, build)? => ("older", None),
        _ => {
            let at = input
                .location
                .as_deref()
                .map(|at| location(asset, at).ok_or_else(|| invalid("Unknown location in the web app.").at("location")))
                .transpose()?;
            (version, at)
        }
    };
    if input.request.is_some() && kind != "answer" {
        return Err(invalid("Only an unreadable answer has a request number.").at("request"));
    }
    Ok(event::app::failed { kind, page, error, at, version, answer_request: input.request })
}
