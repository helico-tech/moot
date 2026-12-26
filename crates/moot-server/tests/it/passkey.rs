//! An authenticator in software, with what a browser adds: docs/references/passkeys.md, "Tests". It says what a real one would,
//! unless a test wants it to say something else.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use web_push_native::p256::ecdsa::{Signature, SigningKey, signature::Signer};

/// A passkey: both halves of it.
#[derive(Clone)]
pub struct Passkey {
    key: SigningKey,
    pub id: Vec<u8>,
    /// Whose it is: the bytes that the server knows an account by.
    pub user: Vec<u8>,
}

/// What an answer says.
pub struct Says {
    pub kind: &'static str,
    pub challenge: String,
    /// The address that the browser has open.
    pub origin: String,
    pub host: String,
    /// `0x04` is that the person was asked for a finger, a face or a PIN.
    pub flags: u8,
    pub counter: u32,
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).unwrap();
    bytes
}

fn base64(bytes: impl AsRef<[u8]>) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

impl Says {
    fn to(start: &Value, kind: &'static str, flags: u8, origin: &str) -> Self {
        let options = &start["options"]["publicKey"];
        let host = options["rp"]["id"].as_str().or(options["rpId"].as_str()).unwrap().to_string();
        let challenge = options["challenge"].as_str().unwrap().to_string();
        Self { kind, challenge, origin: origin.into(), host, flags, counter: 0 }
    }

    fn client_data(&self) -> String {
        let Self { kind, challenge, origin, .. } = self;
        json!({"type": kind, "challenge": challenge, "origin": origin, "crossOrigin": false}).to_string()
    }

    fn data(&self) -> Vec<u8> {
        [&Sha256::digest(&self.host)[..], &[self.flags], &self.counter.to_be_bytes()].concat()
    }
}

impl Passkey {
    /// Answers `….start` with a new one, in a browser that has `origin` open: the `credential` for `….finish`.
    pub fn make(start: &Value, origin: &str) -> (Self, Value) {
        Self::make_with(start, origin, |_| {})
    }

    pub fn make_with(start: &Value, origin: &str, change: impl FnOnce(&mut Says)) -> (Self, Value) {
        let user = start["options"]["publicKey"]["user"]["id"].as_str().unwrap();
        let key = SigningKey::from_slice(&random::<32>()).unwrap();
        let new = Self { key, id: random::<16>().into(), user: URL_SAFE_NO_PAD.decode(user).unwrap() };
        let answer = new.made(start, origin, change);
        (new, answer)
    }

    /// The same key again, as the answer to another start.
    pub fn made(&self, start: &Value, origin: &str, change: impl FnOnce(&mut Says)) -> Value {
        let mut says = Says::to(start, "webauthn.create", 0x5d, origin);
        change(&mut says);
        let point = self.key.verifying_key().to_sec1_point(false);
        let (x, y) = (point.x().unwrap(), point.y().unwrap());
        // CBOR: a P-256 key for ES256, and around it the answer without an attestation.
        let public = [&b"\xa5\x01\x02\x03\x26\x20\x01\x21\x58\x20"[..], x, b"\x22\x58\x20", y].concat();
        let id_length = (self.id.len() as u16).to_be_bytes();
        let data = [&says.data()[..], &[0; 16], &id_length, &self.id, &public].concat();
        let length = (data.len() as u16).to_be_bytes();
        let object = [&b"\xa3\x63fmt\x64none\x67attStmt\xa0\x68authData\x59"[..], &length, &data].concat();
        self.answer(json!({
            "clientDataJSON": base64(says.client_data()), "attestationObject": base64(object), "transports": ["internal"],
        }))
    }

    /// Answers `auth.start`.
    pub fn show(&self, start: &Value, origin: &str) -> Value {
        self.show_with(start, origin, |_| {})
    }

    pub fn show_with(&self, start: &Value, origin: &str, change: impl FnOnce(&mut Says)) -> Value {
        let mut says = Says::to(start, "webauthn.get", 0x1d, origin);
        change(&mut says);
        let (data, client_data) = (says.data(), says.client_data());
        let signature: Signature = self.key.sign(&[&data[..], &Sha256::digest(&client_data)].concat());
        self.answer(json!({
            "clientDataJSON": base64(client_data), "authenticatorData": base64(data),
            "signature": base64(signature.to_der()), "userHandle": base64(&self.user),
        }))
    }

    fn answer(&self, response: Value) -> Value {
        let id = base64(&self.id);
        json!({"id": id, "rawId": id, "type": "public-key", "response": response, "clientExtensionResults": {}})
    }
}
