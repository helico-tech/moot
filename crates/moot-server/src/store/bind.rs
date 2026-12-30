//! Shapes accepted by every driver. Values never become part of a statement.
macro_rules! params {
    ($($value:expr),* $(,)?) => {
        &[$(&$value as &dyn $crate::store::bind::Value),*] as &[&dyn $crate::store::bind::Value]
    };
}
pub(super) use params;

#[cfg_attr(target_arch = "wasm32", path = "worker_bind.rs")]
#[cfg_attr(not(target_arch = "wasm32"), path = "native_bind.rs")]
mod driver;
pub use driver::{Bind, Value};

/// The Worker passes integers through JavaScript numbers. Native drivers keep all 64 bits.
pub(super) fn exact_integer(value: i64) -> bool {
    !cfg!(target_arch = "wasm32") || value.unsigned_abs() < (1 << 53)
}

/// For a comparison with `CAST(?N AS BIGINT)` only. A requested id, cursor or date
/// can exceed the exact integer range of a JS number. Never round it to a real id.
#[cfg(target_arch = "wasm32")]
pub fn comparison(value: i64) -> String {
    value.to_string()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn comparison(value: i64) -> i64 {
    value
}

impl Bind for &[&dyn Value] {
    fn values(&self) -> impl ExactSizeIterator<Item = &dyn Value> {
        self.iter().copied()
    }
}

impl<A: Value, B: Value> Bind for (A, B) {
    fn values(&self) -> impl ExactSizeIterator<Item = &dyn Value> {
        [&self.0 as &dyn Value, &self.1].into_iter()
    }
}

impl<A: Value, B: Value, C: Value> Bind for (A, B, C) {
    fn values(&self) -> impl ExactSizeIterator<Item = &dyn Value> {
        [&self.0 as &dyn Value, &self.1, &self.2].into_iter()
    }
}

// Only one element type for length zero, so a bare [] needs no annotation.
impl Bind for [&dyn Value; 0] {
    fn values(&self) -> impl ExactSizeIterator<Item = &dyn Value> {
        std::iter::empty()
    }
}

macro_rules! arrays {
    ($($n:literal),+) => {$(
        impl<T: Value> Bind for [T; $n] {
            fn values(&self) -> impl ExactSizeIterator<Item = &dyn Value> {
                self.iter().map(|value| value as &dyn Value)
            }
        }
    )+};
}
arrays!(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12);
