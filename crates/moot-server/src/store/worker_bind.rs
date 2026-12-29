//! The Durable Object SQL API accepts null, numbers, strings and ArrayBuffers.
use js_sys::Uint8Array;
use js_sys::wasm_bindgen::JsValue;

use crate::store::{QueryError as Error, QueryResult as Result};

pub trait Bind {
    fn values(&self) -> impl ExactSizeIterator<Item = &dyn Value>;
}

pub trait Value {
    fn parameter(&self) -> Result<JsValue>;
}

impl<T: Value + ?Sized> Value for &T {
    fn parameter(&self) -> Result<JsValue> {
        T::parameter(self)
    }
}

impl<T: Value> Value for Option<T> {
    fn parameter(&self) -> Result<JsValue> {
        self.as_ref().map_or(Ok(JsValue::NULL), Value::parameter)
    }
}

impl Value for i64 {
    fn parameter(&self) -> Result<JsValue> {
        if self.unsigned_abs() > (1 << 53) - 1 {
            return Err(Error::Value);
        }
        Ok(JsValue::from_f64(*self as f64))
    }
}

macro_rules! integers {
    ($($t:ty),+) => {$(
        impl Value for $t {
            fn parameter(&self) -> Result<JsValue> {
                i64::from(*self).parameter()
            }
        }
    )+};
}
integers!(bool, i32, u16, u32);

impl Value for str {
    fn parameter(&self) -> Result<JsValue> {
        Ok(JsValue::from_str(self))
    }
}

impl Value for String {
    fn parameter(&self) -> Result<JsValue> {
        self.as_str().parameter()
    }
}

impl Value for [u8] {
    fn parameter(&self) -> Result<JsValue> {
        Ok(Uint8Array::new_from_slice(self).buffer().into())
    }
}

impl<const N: usize> Value for [u8; N] {
    fn parameter(&self) -> Result<JsValue> {
        self.as_slice().parameter()
    }
}

impl Value for Vec<u8> {
    fn parameter(&self) -> Result<JsValue> {
        self.as_slice().parameter()
    }
}
