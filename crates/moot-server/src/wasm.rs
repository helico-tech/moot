//! JS isolate. No process uptime, threads or persistent in-memory timer.
use moot_api::{ApiError, DID_NOT_WORK, ErrorCode, Time};

#[derive(Clone, Copy, Debug, Default)]
pub struct Clock;

impl Clock {
    /// Wall time during a request. It need not advance between I/O calls.
    pub fn now(&self) -> Time {
        Time(js_sys::Date::now() as i64)
    }
}

pub(crate) fn no_random() -> ApiError {
    ApiError::new(ErrorCode::Internal, DID_NOT_WORK)
}
