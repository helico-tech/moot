//! Synchronous SQL transport for the test. The containing Durable Object owns transactionSync.
// The unmodified queries convert rusqlite errors. Here both use the same error type.
#![allow(clippy::needless_question_mark)]
use js_sys::Function;
use moot_api::{ApiError, ErrorCode, Time};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use wasm_bindgen::JsValue;

pub type Result<T> = std::result::Result<T, Error>;
pub enum Error {
    Api(ApiError),
    Other(String),
    NoRow,
    Sql,
    Json,
    FromSqlConversionFailure(usize, Type, Box<serde_json::Error>),
}

pub enum Type {
    Text,
}

impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        Self::Json
    }
}

impl From<ApiError> for Error {
    fn from(e: ApiError) -> Self {
        Self::Api(e)
    }
}

impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        match e {
            Error::Api(e) => e,
            Error::Other(message) => Self::new(ErrorCode::Internal, message),
            _ => Self::new(ErrorCode::Internal, "Storage failed"),
        }
    }
}

trait Optional<T> {
    fn optional(self) -> Result<Option<T>>;
}
impl<T> Optional<T> for Result<T> {
    fn optional(self) -> Result<Option<T>> {
        match self {
            Err(Error::NoRow) => Ok(None),
            other => other.map(Some),
        }
    }
}

#[derive(Deserialize)]
struct Row(Vec<Value>);

trait Column: Sized {
    fn read(value: &Value) -> Result<Self>;
}
macro_rules! column {
    ($($t:ty),*) => { $(impl Column for $t {
        fn read(value: &Value) -> Result<Self> { Ok(Self::deserialize(value)?) }
    })* };
}
column!(String, i64, u32, [u8; 16], [u8; 32]);
impl Column for bool {
    fn read(value: &Value) -> Result<Self> {
        match value.as_i64() {
            Some(0) => Ok(false),
            Some(1) => Ok(true),
            _ => Err(Error::Sql),
        }
    }
}
impl<T: Column> Column for Option<T> {
    fn read(value: &Value) -> Result<Self> {
        if value.is_null() { Ok(None) } else { T::read(value).map(Some) }
    }
}
struct Text<'a>(&'a Value);
impl Text<'_> {
    fn as_str(&self) -> Result<&str> {
        self.0.as_str().ok_or(Error::Sql)
    }
}
impl Row {
    fn text(&self, i: usize) -> Result<std::borrow::Cow<'_, str>> {
        self.0.get(i).and_then(Value::as_str).map(std::borrow::Cow::Borrowed).ok_or(Error::Sql)
    }

    fn json<T: serde::de::DeserializeOwned>(&self, i: usize) -> Result<T> {
        Ok(serde_json::from_str(self.get_ref(i)?.as_str()?)?)
    }

    fn get<I: TryInto<usize>, T: Column>(&self, i: I) -> Result<T> {
        let index = i.try_into().map_err(|_| Error::Sql)?;
        T::read(self.0.get(index).ok_or(Error::Sql)?)
    }
    fn get_ref(&self, i: usize) -> Result<Text<'_>> {
        Ok(Text(self.0.get(i).ok_or(Error::Sql)?))
    }
}
impl TryFrom<&Row> for (i64, i64, String, String) {
    type Error = Error;
    fn try_from(r: &Row) -> Result<Self> {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
    }
}

mod bind {
    include!("comparison.rs");
}

// Values are serialized separately. The bridge never edits SQL or interpolates data.
macro_rules! params {
    ($($value:expr),+ $(,)?) => { vec![$(serde_json::to_value(&$value)?),+] };
}
trait Bind: Serialize {}
impl Bind for Vec<Value> {}
impl Bind for [(); 0] {}
impl<T: Serialize> Bind for [T; 1] {}
impl<T: Serialize> Bind for [T; 2] {}
impl<T: Serialize> Bind for [T; 4] {}

#[derive(Clone)]
pub struct Transaction(pub Function);
struct Statement<'a>(&'a Transaction, &'a str);

impl Transaction {
    fn is_postgres(&self) -> bool {
        false
    }
    fn prepare_cached<'a>(&'a self, sql: &'a str) -> Result<Statement<'a>> {
        Ok(Statement(self, sql))
    }
    fn query_row<T>(&self, sql: &str, values: impl Bind, map: impl FnOnce(&Row) -> Result<T>) -> Result<T> {
        self.prepare_cached(sql)?.query_row(values, map)
    }
    fn execute(&self, sql: &str, values: impl Bind) -> Result<usize> {
        self.prepare_cached(sql)?.execute(values)
    }
}
impl Statement<'_> {
    fn run(&self, values: impl Bind, changes: bool) -> Result<String> {
        let args = serde_json::to_string(&values)?;
        let Self(Transaction(exec), sql) = self;
        exec.call3(&JsValue::NULL, &(*sql).into(), &args.into(), &changes.into())
            .map_err(|_| Error::Sql)?
            .as_string()
            .ok_or(Error::Sql)
    }
    fn rows(&self, values: impl Bind) -> Result<Vec<Row>> {
        Ok(serde_json::from_str(&self.run(values, false)?)?)
    }
    fn query_row<T>(&self, values: impl Bind, map: impl FnOnce(&Row) -> Result<T>) -> Result<T> {
        map(self.rows(values)?.first().ok_or(Error::NoRow)?)
    }
    fn query_map<T>(
        &self,
        values: impl Bind,
        mut map: impl FnMut(&Row) -> Result<T>,
    ) -> Result<impl Iterator<Item = Result<T>>> {
        Ok(self.rows(values)?.into_iter().map(move |row| map(&row)))
    }
    fn exists(&self, values: impl Bind) -> Result<bool> {
        Ok(!self.rows(values)?.is_empty())
    }
    fn execute(&mut self, values: impl Bind) -> Result<usize> {
        Ok(serde_json::from_str(&self.run(values, true)?)?)
    }
}

pub fn connect_to_provider(_: &Transaction, _: i64, who: &std::convert::Infallible) -> Result<()> {
    match *who {}
}
mod accounts {
    use super::Result as QueryResult;
    use super::*;
    use crate::{
        Uid,
        auth::{OpenSession, SignedIn, With},
        passkeys::New,
    };
    use moot_api::Account;
    include!("accounts.rs");
}
mod files {
    use super::*;
    use crate::text;
    use moot_api::File;
    include!("files.rs");
    pub(super) use file_json;
}
mod channels {
    use super::Result as QueryResult;
    use super::files::file_url;
    use super::*;
    use crate::{Uid, text};
    use moot_server::secrets;
    use moot_api::{ChannelKind, ChannelRef, Role, User, UserKind, UserRef, Workspace};
    use std::collections::BTreeSet;
    include!("channels.rs");
}
mod messages {
    use super::Result as QueryResult;
    use super::files::file_json;
    use super::*;
    use crate::mentions::Named;
    use moot_api::{Message, ThreadState};
    include!("messages.rs");
}
mod events {
    use super::Result as QueryResult;
    use super::*;
    use moot_api::{Event, EventBody};
    include!("events.rs");
}
pub use accounts::*;
pub use channels::*;
pub use events::*;
pub use files::{attach, is_upload_of};
pub use messages::*;

#[derive(Default)]
pub struct Out {
    pub events: Vec<Sent>,
    pub check: Vec<i64>,
    pub trimmed: Vec<i64>,
}

impl Out {
    // The local harness has no native setup-link watcher.
    pub fn setup(&mut self, _: i64) {}
}

impl Transaction {
    pub async fn read<T>(&self, f: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        f(self)
    }

    pub async fn write<T>(&self, f: impl FnOnce(&Transaction, &mut Out) -> Result<T>) -> Result<T> {
        let mut out = Out::default();
        let result = f(self, &mut out)?;
        let at = crate::Clock.now();
        for sent in &out.events {
            events::add_event(self, sent, at)?;
        }
        Ok(result)
    }
}
