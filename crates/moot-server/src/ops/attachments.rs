use moot_api::{ApiError, ErrorCode};

pub fn gone() -> ApiError {
    ApiError::new(ErrorCode::NotFound, "That file is gone.")
}
