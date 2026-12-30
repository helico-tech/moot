//! One message on both SQLite hosts. Open the request in memory; no receiver or connection.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use moot_api::{ErrorCode, Level, PushKey, Role, Time};
use serde_json::{Value, json};
use web_push_native::jwt_simple::prelude::{
    ECDSAP256PublicKeyLike, ES256PublicKey, NoCustomClaims, VerificationOptions,
};
use web_push_native::p256::{SecretKey, elliptic_curve::sec1::ToSec1Point};

use crate::membership::{self, Person};
use crate::mentions;
use crate::push_protocol::{self, News, check, news};
use crate::store::{self, NewUser, Out, Result, Subscription, Transaction};

const ENDPOINT: &str = "https://fcm.googleapis.com/fcm/send/not-a-real-browser";
const AUTH: [u8; 16] = [9; 16];

pub fn prepare(tx: &Transaction, out: &mut Out) -> Result<Option<(News, PushKey)>> {
    let owner = Person { account_id: 1, uid: [1; 16], handle: "ana".into(), name: "Ana".into() };
    store::set_place(tx, 42, "team")?;
    membership::first_things(tx, out, &owner, "Team", Time(1))?;
    let Some(private) = store::push_key(tx)? else { return Ok(None) };
    let Ok(key) = push_protocol::public_key(Some(&private)) else { return Ok(None) };
    let user = NewUser { account: Some([2; 16]), handle: "ben", name: "Ben", role: Role::Member };
    let ben = store::add_user(tx, &user, Time(2))?;
    store::add_member(tx, 1, ben, Time(2))?;
    let Ok(secret) = SecretKey::from_slice(&[7; 32]) else { return Ok(None) };
    let to = Subscription {
        user_id: ben,
        session_id: 2,
        endpoint: ENDPOINT.into(),
        p256dh: URL_SAFE_NO_PAD.encode(secret.public_key().to_sec1_point(false).as_bytes()),
        auth: URL_SAFE_NO_PAD.encode([8; 16]),
    };
    for (field, wrong) in [
        ("endpoint", Subscription { endpoint: "https://fcm.googleapis.com.example/".into(), ..to.clone() }),
        ("p256dh", Subscription { p256dh: URL_SAFE_NO_PAD.encode([0; 65]), ..to.clone() }),
        ("auth", Subscription { auth: URL_SAFE_NO_PAD.encode([9; 15]), ..to.clone() }),
    ] {
        if !check(&wrong).is_err_and(|e| e.code == ErrorCode::Invalid && e.field.as_deref() == Some(field)) {
            return Ok(None);
        }
    }
    store::add_subscription(tx, &to, Time(3))?;
    let root = store::add_message(tx, 1, ben, "Ready?", None, None, Time(4))?;
    let id = store::add_message(tx, 1, 1, "No", Some(root), None, Time(5))?;
    store::set_mentions(tx, id, Some(root), &mentions::named("No"))?;
    if store::push_message(tx, id, ben)?.is_none()
        || store::push_message(tx, id, 1)?.is_some()
        || store::push_message(tx, root, ben)?.is_some()
        || push_protocol::recipients(tx, id)? != [vec![to.clone()]]
    {
        return Ok(None);
    }
    store::set_notify(tx, 1, ben, Level::None)?;
    if news(tx, id, check(&to)?)?.is_some() {
        return Ok(None);
    }
    store::set_notify(tx, 1, ben, Level::Default)?;
    store::edit_message(tx, id, "**Yes**\n[plan](https://team.example/)", Time(6))?;
    store::turn_pushes_off(tx, ben)?;
    if news(tx, id, check(&to)?)?.is_some()
        || !store::add_subscription(tx, &to, Time(7))
            .is_err_and(|e| matches!(e, store::Error::Api(e) if e.code == ErrorCode::Gone))
    {
        return Ok(None);
    }
    let fresh = Subscription { auth: URL_SAFE_NO_PAD.encode(AUTH), ..to.clone() };
    store::add_subscription(tx, &fresh, Time(8))?;
    if news(tx, id, check(&to)?)?.is_some() {
        return Ok(None);
    }
    Ok(news(tx, id, check(&fresh)?)?.map(|ready| (ready, key)))
}

/// Check the exact encrypted snapshot, including the public half of the stored key and the isolate clock.
pub fn verify((ready, key): (News, PushKey), now: Time) -> Option<()> {
    let post = ready.encrypt(2, Some("https://moot.example")).ok()?;
    let headers = post.headers();
    if post.method() != "POST"
        || post.uri() != ENDPOINT
        || headers.get("ttl")? != "43200"
        || headers.get("urgency")? != "high"
        || headers.get("content-encoding")? != "aes128gcm"
    {
        return None;
    }
    let auth = headers.get("authorization")?.to_str().ok()?;
    let (token, public) = auth.strip_prefix("vapid t=")?.split_once(", k=")?;
    if public != key.key {
        return None;
    }
    let public = ES256PublicKey::from_bytes(&URL_SAFE_NO_PAD.decode(public).ok()?).ok()?;
    let options = VerificationOptions {
        allowed_audiences: Some(["https://fcm.googleapis.com".to_string()].into()),
        required_subject: Some("https://moot.example".into()),
        ..Default::default()
    };
    let claims = public.verify_token::<NoCustomClaims>(token, Some(options)).ok()?;
    let expires = claims.expires_at?.as_secs();
    if expires.abs_diff(now.0 as u64 / 1000 + 43_200) > 5 {
        return None;
    }
    let browser = SecretKey::from_slice(&[7; 32]).ok()?;
    let bytes = web_push_native::decrypt(post.into_body(), &browser, &AUTH).ok()?;
    let body: Value = serde_json::from_slice(&bytes).ok()?;
    let expected = json!({
        "title": "Ana in #general · Team", "body": "Yes plan", "tag": "42-message-2", "url": "/team/c/1/t/1?m=2"
    });
    (body == expected).then_some(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[tokio::test]
async fn a_thread_push_is_checked_signed_and_encrypted() {
    let db = store::Store::in_memory(store::Kind::Workspace, crate::Clock::default()).unwrap();
    let prepared = db.write(prepare).await.unwrap().unwrap();
    assert!(verify(prepared, crate::Clock::default().now()).is_some());
}
