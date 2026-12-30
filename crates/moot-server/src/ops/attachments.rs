use moot_api::{ApiError, ErrorCode};

/// The same words for one that somebody else has: nobody learns that there is one.
pub fn gone() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "That file is gone.")
}
