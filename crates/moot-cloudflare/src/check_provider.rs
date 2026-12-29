//! Local workerd only. The two callbacks in check-provider.mjs simulate a browser and a provider, without Fetch.
use std::collections::HashMap;
use std::io::ErrorKind;

use js_sys::{
    Function, Promise,
    futures::{JsFuture, future_to_promise},
};
use moot_api::Time;
use moot_server::{
    Clock,
    oidc::{self, Aim, Browser, Error, HttpRequest, HttpResponse, Protocol},
    passkeys::{self, Attempts, What, Whose},
};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn check_provider(browser: Function, provider: Function, advance: bool) -> Promise {
    future_to_promise(async move {
        let result = match run(browser, provider, advance).await {
            Ok(()) => "verified",
            Err(Error::Failed(_, why) | Error::Unreachable(_, why, _)) => why,
            Err(Error::Cancelled) => "cancelled",
            Err(Error::Attempt(_)) => "attempt",
        };
        Ok(result.into())
    })
}

async fn run(browser: Function, provider: Function, advance: bool) -> Result<(), Error> {
    let http = |request: HttpRequest| {
        let basic = request.headers().get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default();
        let response = provider.call4(
            &JsValue::UNDEFINED,
            &request.method().as_str().into(),
            &request.uri().to_string().into(),
            &basic.into(),
            &String::from_utf8_lossy(request.body()).as_ref().into(),
        );
        async move {
            let bad = ErrorKind::Other;
            let promise = response.and_then(JsCast::dyn_into::<Promise>).map_err(|_| bad)?;
            let reply = JsFuture::from(promise).await.map_err(|_| bad)?.as_string().ok_or(bad)?;
            let (status, body): (u16, String) = serde_json::from_str(&reply).map_err(|_| bad)?;
            let mut answer = HttpResponse::new(body.into_bytes());
            *answer.status_mut() = status.try_into().map_err(|_| bad)?;
            Ok(answer)
        }
    };
    let invalid = || Error::Failed("fixture", "invalid");
    let issuer = oidc::issuer("https://id.example").map_err(|_| invalid())?;
    let protocol = Protocol::new(issuer, "moot", "not-a-real-secret", http);
    let site = passkeys::sites(Some("https://moot.example"), None).pop().ok_or_else(invalid)?;
    let attempts = Attempts::default();
    let aim = Aim::Again { session: 1, to: "/".into(), question: None };
    let tied = Browser::new("not-a-real-cookie", None);
    let url = protocol.authorize(&site, aim, tied, &attempts, Whose::Account(1), &Clock).await?;
    let callback =
        browser.call1(&JsValue::UNDEFINED, &url.into()).map_err(|_| invalid())?.as_string().ok_or_else(invalid)?;
    let mut said: HashMap<String, String> = serde_json::from_str(&callback).map_err(|_| invalid())?;
    let state = said.remove("state").ok_or_else(invalid)?;
    let now = Clock.now();
    let What::AtProvider { browser, nonce, verifier, .. } =
        attempts.take(&state, &site, now).map_err(Error::Attempt)?
    else {
        return Err(invalid());
    };
    if browser != tied || attempts.take(&state, &site, now).is_ok() {
        return Err(invalid());
    }
    // The test token expires in one minute of real time. Only the injected verifier clock advances.
    let at = if advance { Time(now.0 + 120_000) } else { now };
    let (who, asked) = protocol.check(&site, &mut said, &nonce, verifier, || at).await?;
    if who.issuer != "https://id.example" || who.subject != "7" || asked != Some(Time(123_000)) {
        return Err(invalid());
    }
    Ok(())
}
