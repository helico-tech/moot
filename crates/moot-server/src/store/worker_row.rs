//! Positional reads: a join may return the same column name more than once.
use std::borrow::Cow;

use js_sys::wasm_bindgen::{JsCast, JsValue};
use js_sys::{Array, ArrayBuffer, Number, Uint8Array};

use super::{QueryError as Error, QueryResult as Result};

pub struct Row(Array);

impl Row {
    pub(super) fn of(raw: JsValue) -> Result<Self> {
        raw.dyn_into().map(Self).map_err(|_| Error::Value)
    }

    pub(super) fn text(&self, index: usize) -> Result<Cow<'_, str>> {
        self.get(index).map(Cow::Owned)
    }

    pub(super) fn optional_text(&self, index: usize) -> Result<Option<Cow<'_, str>>> {
        self.get::<_, Option<String>>(index).map(|text| text.map(Cow::Owned))
    }

    pub fn json<T: serde::de::DeserializeOwned>(&self, index: usize) -> Result<T> {
        serde_json::from_str(&self.get::<_, String>(index)?).map_err(|_| Error::Value)
    }

    pub fn get<I: TryInto<u32>, T: Column>(&self, index: I) -> Result<T> {
        T::read(self.0.get(index.try_into().map_err(|_| Error::Value)?))
    }
}

pub trait Column: Sized {
    fn read(value: JsValue) -> Result<Self>;
}

impl Column for i64 {
    fn read(value: JsValue) -> Result<Self> {
        if !Number::is_safe_integer(&value) {
            return Err(Error::Value);
        }
        value.as_f64().map(|n| n as i64).ok_or(Error::Value)
    }
}

macro_rules! integers {
    ($($t:ty),+) => {$(
        impl Column for $t {
            fn read(value: JsValue) -> Result<Self> {
                Self::try_from(i64::read(value)?).map_err(|_| Error::Value)
            }
        }
    )+};
}
integers!(usize, i32, u16, u32);

impl Column for bool {
    fn read(value: JsValue) -> Result<Self> {
        match i64::read(value)? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Error::Value),
        }
    }
}

impl Column for String {
    fn read(value: JsValue) -> Result<Self> {
        value.as_string().ok_or(Error::Value)
    }
}

impl Column for Vec<u8> {
    fn read(value: JsValue) -> Result<Self> {
        let bytes = value.dyn_into::<ArrayBuffer>().map_err(|_| Error::Value)?;
        Ok(Uint8Array::new(&bytes).to_vec())
    }
}

impl<const N: usize> Column for [u8; N] {
    fn read(value: JsValue) -> Result<Self> {
        Vec::<u8>::read(value)?.try_into().map_err(|_| Error::Value)
    }
}

impl<T: Column> Column for Option<T> {
    fn read(value: JsValue) -> Result<Self> {
        if value.is_null() { Ok(None) } else { T::read(value).map(Some) }
    }
}
