//! Rules for tokens in either scope.
use crate::input::invalid;
use crate::{text, time};
use moot_api::{ApiError, Time};

/// And about one that would end: its name, whose it is, and when it was last used.
pub(crate) fn lines(name: &str, of: &str, last_used_at: Option<Time>, current: bool, now: Time) -> Vec<String> {
    let used = last_used_at.map_or("never used".into(), |at| format!("last used {}", time::ago(at, now)));
    let own = current.then(|| "This is the one that you are using.".into());
    [format!("{}, of @{of}, {used}", text::quoted(name))].into_iter().chain(own).collect()
}

/// Whoever is in a browser asks with none.
pub(crate) fn which_one() -> ApiError {
    invalid("token_id is missing. It is a whole number.").at("token_id")
}
