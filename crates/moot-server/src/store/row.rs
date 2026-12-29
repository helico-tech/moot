//! Store mappers read the same borrowed column values from either database.

use std::borrow::{Borrow, Cow};

use rusqlite::types::{FromSql, FromSqlError, Type, ValueRef};
use rusqlite::{Error, Result};
use tokio_postgres::types::Type as PgType;

pub enum Row<'a> {
    Sqlite(&'a rusqlite::Row<'a>),
    Postgres(&'a tokio_postgres::Row),
}

impl Row<'_> {
    pub(super) fn text(&self, index: usize) -> Result<Cow<'_, str>> {
        Ok(Cow::Borrowed(self.get_ref(index)?.as_str()?))
    }

    pub(super) fn optional_text(&self, index: usize) -> Result<Option<Cow<'_, str>>> {
        Ok(self.get_ref(index)?.as_str_or_null()?.map(Cow::Borrowed))
    }

    pub fn json<T: serde::de::DeserializeOwned>(&self, index: usize) -> Result<T> {
        let wrong = |e| Error::FromSqlConversionFailure(index, Type::Text, Box::new(e));
        serde_json::from_str(self.get_ref(index)?.as_str()?).map_err(wrong)
    }

    pub fn get<I: Borrow<usize>, T: FromSql>(&self, index: I) -> Result<T> {
        let index = *index.borrow();
        if let Self::Sqlite(row) = self {
            return row.get(index);
        }
        let value = self.get_ref(index)?;
        T::column_result(value).map_err(|error| match error {
            FromSqlError::OutOfRange(n) => Error::IntegralValueOutOfRange(index, n),
            FromSqlError::InvalidType => Error::InvalidColumnType(index, String::new(), value.data_type()),
            _ => Error::FromSqlConversionFailure(index, value.data_type(), error.into()),
        })
    }

    pub fn get_ref(&self, index: usize) -> Result<ValueRef<'_>> {
        let pg = match self {
            Self::Sqlite(row) => return row.get_ref(index),
            Self::Postgres(row) => row,
        };
        let column = pg.columns().get(index).ok_or(Error::InvalidColumnIndex(index))?;
        let invalid = || Error::FromSqlConversionFailure(index, Type::Null, "Could not read Postgres column.".into());
        match *column.type_() {
            PgType::TEXT | PgType::VARCHAR => pg.try_get::<_, Option<&str>>(index).map(ValueRef::from),
            PgType::BYTEA => pg.try_get::<_, Option<&[u8]>>(index).map(ValueRef::from),
            PgType::BOOL => pg.try_get::<_, Option<bool>>(index).map(integer),
            PgType::INT2 => pg.try_get::<_, Option<i16>>(index).map(integer),
            PgType::INT4 => pg.try_get::<_, Option<i32>>(index).map(integer),
            PgType::INT8 => pg.try_get::<_, Option<i64>>(index).map(integer),
            _ => return Err(invalid()),
        }
        .map_err(|_| invalid())
    }
}

fn integer(value: Option<impl Into<i64>>) -> ValueRef<'static> {
    value.map_or(ValueRef::Null, |n| ValueRef::Integer(n.into()))
}

macro_rules! tuple {
    ($($field:ident: $index:literal),+) => {
        impl<$($field: FromSql),+> TryFrom<&Row<'_>> for ($($field,)+) {
            type Error = Error;

            fn try_from(row: &Row<'_>) -> Result<Self> {
                Ok(($(row.get($index)?,)+))
            }
        }
    };
}

tuple!(A: 0, B: 1);
tuple!(A: 0, B: 1, C: 2);
tuple!(A: 0, B: 1, C: 2, D: 3);
tuple!(A: 0, B: 1, C: 2, D: 3, E: 4, F: 5);
