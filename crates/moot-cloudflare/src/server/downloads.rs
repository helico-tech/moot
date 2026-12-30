//! Only Server holds the in-memory address book. Never return the private plan to a client.
use super::{Request, Result, Server, json, response, unavailable};
use crate::workspace::Source;
use js_sys::Uint8Array;
use moot_api::ErrorBody;
use moot_server::{
    Clock,
    addresses::{self, Addresses},
    attachments, download, secrets,
    store::lifecycle::{Key, Membership},
};
use serde::Deserialize;
use serde_json::Value;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

#[derive(Clone)]
pub(crate) struct Grant {
    pub(super) key: Key,
    pub(super) membership: Membership,
    pub(super) login: Login,
}

#[derive(Clone, Copy)]
pub(super) enum Login {
    Session([u8; 32]),
    Bearer([u8; 32]),
}

#[derive(Clone, Deserialize)]
pub(super) struct Bytes {
    pub(super) id: String,
    key: Option<String>,
    range: Option<String>,
    if_range: Option<String>,
    if_none_match: Option<String>,
}

impl Request {
    fn login(&self) -> Result<Option<Login>> {
        if let Some(token) = self.bearer() {
            return Ok(Some(Login::Bearer(secrets::hash(token))));
        }
        Ok(self.session()?.map(|value| Login::Session(secrets::hash(value))))
    }
}

impl Server {
    pub(super) async fn download(
        &self,
        mut request: Request,
        addresses: Rc<Addresses<Grant>>,
        checked: Option<String>,
        content: Option<Uint8Array>,
    ) -> Result<Value> {
        let grant = match &request.bytes {
            Some(Bytes { id, key: Some(key), .. }) => {
                Some(addresses.download(key, id.parse().map_err(|_| addresses::ended())?, Clock.now())?)
            }
            _ => None,
        };
        let checked =
            checked.map(|text| serde_json::from_str::<Source>(&text)).transpose().map_err(|_| unavailable())?;
        request.checked_workspace = checked.as_ref().map(|one| one.key.clone());
        let login = if checked.is_some() && request.bytes.is_none() { request.login()? } else { None };
        let site = request.site.clone();
        let bytes = request.bytes.clone();
        let source: Source =
            serde_json::from_value(self.request(request, false, None, grant).await?).map_err(|_| unavailable())?;
        let Some(checked) = checked else {
            let delivery = bytes.map(|b| {
                download::delivery(
                    &source.file,
                    &source.digest,
                    b.range.as_deref(),
                    b.if_range.as_deref().map(str::as_bytes),
                    b.if_none_match.as_deref().into_iter(),
                )
            });
            let error = delivery.as_ref().filter(|d| d.status == 416).map(|_| ErrorBody { error: download::no_part() });
            return json((source, delivery, error));
        };
        // Admission and the mapping were just read again. Do not mix generations across a wait for R2.
        if source != checked {
            return Err(unavailable());
        }
        if bytes.is_some() {
            return Ok(Value::Null);
        }
        let content = if source.inline {
            let bytes = content.filter(|b| u64::from(b.length()) == source.file.size).ok_or_else(unavailable)?;
            Some(download::inline(&source.file, &bytes.to_vec())?)
        } else {
            None
        };
        let here = format!("{site}/{}", source.key.address);
        let owner = (source.key.id, source.membership.user);
        let grant = Grant { key: source.key, membership: source.membership, login: login.ok_or_else(unavailable)? };
        let address = addresses.for_download(owner, &grant, source.file.id, Clock.now())?;
        json(download::answer(&here, source.file, address, content))
    }
}

#[wasm_bindgen]
pub fn missing_download() -> std::result::Result<JsValue, JsValue> {
    response(Err(attachments::gone()))
}

#[wasm_bindgen]
pub fn download_refusal(active: usize) -> std::result::Result<JsValue, JsValue> {
    if active < attachments::DOWNLOADS {
        return Ok(JsValue::UNDEFINED);
    }
    response(Err(attachments::too_many_at_once(attachments::DOWNLOADS)))
}
