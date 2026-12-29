//! Local test adapter. Only the server's own WebAuthn functions create and check challenges.
use moot_api::{ApiError, ErrorCode};
use wasm_bindgen::prelude::*;

// Distinguish the known stock-library trap from other failures without printing credentials.
#[wasm_bindgen(start)]
pub fn diagnostics() {
    std::panic::set_hook(Box::new(|info| {
        if info.payload_as_str().is_some_and(|s| s.contains("time not implemented")) {
            wasm_bindgen::throw_str("Wasm target has no system clock");
        }
    }));
}

// The native log and database aren't in this experiment. Keep failures opaque.
mod store {
    pub enum Error {
        Other(String),
        Json,
    }

    impl From<serde_json::Error> for Error {
        fn from(_: serde_json::Error) -> Self {
            Self::Json
        }
    }
}

impl From<store::Error> for ApiError {
    fn from(error: store::Error) -> Self {
        let message = match error {
            store::Error::Other(message) => message,
            store::Error::Json => "Cannot encode options".into(),
        };
        Self::new(ErrorCode::Internal, message)
    }
}

fn invalid(message: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::Invalid, message)
}

fn refused(reason: &'static str) -> ApiError {
    // Assert the exact server classification in the test, not just any failed verification.
    match reason {
        "another_challenge" | "another_address" => invalid(reason),
        _ => did_not_work(),
    }
}

type Uid = [u8; 16];
include!("passkeys.rs");

fn denied(error: ApiError) -> JsError {
    JsError::new(&error.message)
}

/// One object per local test, with a single outstanding challenge of each kind.
#[wasm_bindgen]
pub struct Ceremony {
    site: Site,
    registration: Option<(Uid, PasskeyRegistration)>,
    authentication: Option<DiscoverableAuthentication>,
}

#[wasm_bindgen]
impl Ceremony {
    #[wasm_bindgen(constructor)]
    pub fn new(origin: &str) -> Result<Ceremony, JsError> {
        let site = named(Some(origin)).ok_or_else(|| JsError::new("Invalid test origin"))?;
        Ok(Self { site, registration: None, authentication: None })
    }

    pub fn register(&mut self) -> Result<String, JsError> {
        let mut uid = [0; 16];
        getrandom::fill(&mut uid).map_err(|_| JsError::new("No randomness"))?;
        let (options, state) = ask_for_new(&self.site, &uid, "owner", "Test owner", vec![]).map_err(denied)?;
        self.registration = Some((uid, state));
        Ok(serde_json::to_string(&options)?)
    }

    pub fn finish_registration(&mut self, input: &str) -> Result<String, JsError> {
        let (uid, state) = self.registration.take().ok_or_else(|| JsError::new("No registration"))?;
        let credential = serde_json::from_str(input)?;
        check_size(&credential).map_err(denied)?;
        let new = new_one(&self.site, &state, credential, "Chromium".into()).map_err(denied)?;
        Ok(serde_json::to_string(&(uid, new.passkey))?)
    }

    pub fn sign_in(&mut self) -> Result<String, JsError> {
        let (options, state) = ask_for_one(&self.site).map_err(denied)?;
        self.authentication = Some(state);
        Ok(serde_json::to_string(&options)?)
    }

    pub fn finish_sign_in(&mut self, input: &str, stored: &str) -> Result<String, JsError> {
        let state = self.authentication.take().ok_or_else(|| JsError::new("No sign-in"))?;
        let (uid, mut key): (Uid, Passkey) = serde_json::from_str(stored)?;
        let credential = serde_json::from_str(input)?;
        check_size(&credential).map_err(denied)?;
        let claim = claim(&self.site, credential).map_err(denied)?;
        if claim.uid != uid || &claim.credential_id != key.cred_id() {
            return Err(JsError::new("Unknown passkey"));
        }
        let result =
            prove(&self.site, &claim, state, &key).map_err(denied)?.ok_or_else(|| JsError::new("Bad signature"))?;
        key.update_credential(&result);
        Ok(serde_json::to_string(&(uid, key))?)
    }
}
