//! Keep the original values for SQLite. Postgres tells us the type of each parameter when it prepares the query.

use rusqlite::{Error, Params, Result, ToSql, params_from_iter};
use tokio_postgres::types::{ToSql as PgToSql, Type};

type Parameter = Box<dyn PgToSql + Sync + Send>;

macro_rules! params {
    ($($value:expr),* $(,)?) => {
        &[$(&$value as &dyn $crate::store::bind::Value),*] as &[&dyn $crate::store::bind::Value]
    };
}
pub(super) use params;

pub trait Bind {
    fn values(&self) -> impl ExactSizeIterator<Item = &dyn Value>;

    fn sqlite(&self) -> impl Params + '_ {
        params_from_iter(self.values())
    }

    fn pg(&self, types: &[Type]) -> Result<Vec<Parameter>> {
        let values = self.values();
        if values.len() != types.len() {
            return Err(Error::InvalidParameterCount(values.len(), types.len()));
        }
        values.zip(types).map(|(value, ty)| value.pg_value(ty)).collect()
    }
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

// rusqlite's ToSql writes straight to a statement, so it cannot give us the value back.
pub trait Value: ToSql {
    fn pg_value(&self, ty: &Type) -> Result<Parameter>;
}

impl<T: Value + ?Sized> Value for &T {
    fn pg_value(&self, ty: &Type) -> Result<Parameter> {
        T::pg_value(self, ty)
    }
}

impl<T: Value> Value for Option<T> {
    fn pg_value(&self, ty: &Type) -> Result<Parameter> {
        if let Some(value) = self {
            return value.pg_value(ty);
        }
        Ok(match *ty {
            Type::BOOL => Box::new(None::<bool>),
            Type::INT8 => Box::new(None::<i64>),
            Type::INT4 => Box::new(None::<i32>),
            Type::TEXT | Type::VARCHAR => Box::new(None::<String>),
            Type::BYTEA => Box::new(None::<Vec<u8>>),
            _ => return Err(Error::InvalidQuery),
        })
    }
}

impl Value for i64 {
    fn pg_value(&self, ty: &Type) -> Result<Parameter> {
        Ok(match *ty {
            Type::INT8 => Box::new(*self),
            Type::INT4 => Box::new(i32::try_from(*self).map_err(|_| Error::InvalidQuery)?),
            Type::BOOL if matches!(*self, 0 | 1) => Box::new(*self == 1),
            _ => return Err(Error::InvalidQuery),
        })
    }
}

macro_rules! integers {
    ($($t:ty),+) => {$(
        impl Value for $t {
            fn pg_value(&self, ty: &Type) -> Result<Parameter> {
                i64::from(*self).pg_value(ty)
            }
        }
    )+};
}
integers!(bool, i32, u16, u32);

impl Value for str {
    fn pg_value(&self, ty: &Type) -> Result<Parameter> {
        match *ty {
            Type::TEXT | Type::VARCHAR => Ok(Box::new(self.to_owned())),
            _ => Err(Error::InvalidQuery),
        }
    }
}

impl Value for String {
    fn pg_value(&self, ty: &Type) -> Result<Parameter> {
        self.as_str().pg_value(ty)
    }
}

impl Value for [u8] {
    fn pg_value(&self, ty: &Type) -> Result<Parameter> {
        match *ty {
            Type::BYTEA => Ok(Box::new(self.to_vec())),
            _ => Err(Error::InvalidQuery),
        }
    }
}

impl<const N: usize> Value for [u8; N] {
    fn pg_value(&self, ty: &Type) -> Result<Parameter> {
        self.as_slice().pg_value(ty)
    }
}

impl Value for Vec<u8> {
    fn pg_value(&self, ty: &Type) -> Result<Parameter> {
        self.as_slice().pg_value(ty)
    }
}

#[cfg(test)]
mod tests {
    use tokio_postgres::types::IsNull;

    use super::*;

    #[test]
    fn same_parameters_bind_to_sqlite_and_postgres() {
        let values = params![String::from("abc"), &[0_u8, 255], true, 42_u32, i64::MAX];
        let db = rusqlite::Connection::open_in_memory().unwrap();
        let sql = "SELECT ?1 = 'abc' AND ?2 = x'00ff' AND ?3 = 1 AND ?4 = 42 AND ?5 = 9223372036854775807";
        assert!(db.query_row(sql, values.sqlite(), |row| row.get::<_, bool>(0)).unwrap());

        let types = [Type::TEXT, Type::BYTEA, Type::BOOL, Type::INT4, Type::INT8];
        let mut bytes = Default::default();
        for (value, ty) in values.pg(&types).unwrap().iter().zip(&types) {
            assert!(matches!(value.to_sql_checked(ty, &mut bytes).unwrap(), IsNull::No));
        }
        assert_eq!(
            &bytes[..],
            [b"abc".as_slice(), &[0, 255, 1], &42_i32.to_be_bytes(), &i64::MAX.to_be_bytes()].concat()
        );
    }

    #[test]
    fn nulls_take_the_prepared_type() {
        let types = [Type::TEXT, Type::BYTEA, Type::BOOL, Type::INT4, Type::INT8];
        let values = params![None::<&str>, None::<&[u8]>, None::<bool>, None::<u16>, None::<i64>];
        for (value, ty) in values.pg(&types).unwrap().iter().zip(&types) {
            assert!(matches!(value.to_sql_checked(ty, &mut Default::default()).unwrap(), IsNull::Yes));
        }
        assert!(matches!([None::<i64>].pg(&[Type::DATE]), Err(Error::InvalidQuery)));
    }

    #[test]
    fn checks_counts_types_and_ranges() {
        assert!(matches!([].pg(&[]), Ok(values) if values.is_empty()));
        assert!(matches!([1, 2].pg(&[Type::INT8]), Err(Error::InvalidParameterCount(2, 1))));
        assert!(matches!([].pg(&[Type::INT8]), Err(Error::InvalidParameterCount(0, 1))));
        assert!(matches!([2].pg(&[Type::BOOL]), Err(Error::InvalidQuery)));
        assert!(matches!([u32::MAX].pg(&[Type::INT4]), Err(Error::InvalidQuery)));
        assert!(matches!(["text"].pg(&[Type::BYTEA]), Err(Error::InvalidQuery)));
    }
}
