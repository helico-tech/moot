use std::borrow::Cow;
use std::fmt::{self, Display};

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Without i, l, o and u, so that one can read a number out: docs/design/log.md, section 1, "The number of a request".
const SIGNS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// The number of a request, `7k2m9xqd`. It says nothing: only the server's log knows what it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Number([u8; 8]);

impl Number {
    /// Out of 40 of these bits. Whoever makes one takes random ones.
    pub fn of(bits: u64) -> Self {
        let mut signs = [0; 8];
        for (n, sign) in signs.iter_mut().enumerate() {
            *sign = SIGNS[(bits >> (n * 5) & 31) as usize];
        }
        Self(signs)
    }

    pub fn read(text: &str) -> Option<Self> {
        let signs: [u8; 8] = text.as_bytes().try_into().ok()?;
        signs.iter().all(|sign| SIGNS.contains(sign)).then_some(Self(signs))
    }
}

impl Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|sign| write!(f, "{}", char::from(*sign)))
    }
}

impl Serialize for Number {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Number {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = Cow::<str>::deserialize(from)?;
        Self::read(&text).ok_or_else(|| serde::de::Error::custom("no number of a request"))
    }
}

impl JsonSchema for Number {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Number".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string", "format": "request-number", "pattern": "^[0-9a-hjkmnp-tv-z]{8}$"})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_can_be_read_out() {
        assert_eq!(Number::of(0).to_string(), "00000000");
        assert_eq!(Number::of(u64::MAX).to_string(), "zzzzzzzz");
        assert_eq!(Number::of(0b00001_00000).to_string(), "01000000");
        for sign in "ilou".bytes() {
            assert!(!SIGNS.contains(&sign));
        }
        let one = Number::of(0x12_3456_789a);
        assert_eq!(Number::read(&one.to_string()), Some(one));
        assert_eq!(serde_json::from_value::<Number>(serde_json::to_value(one).unwrap()).unwrap(), one);
        for no in ["", "7k2m9xq", "7k2m9xqdd", "7K2M9XQD", "7k2m9xqo", "7k2m é"] {
            assert_eq!(Number::read(no), None, "{no}");
        }
    }
}
