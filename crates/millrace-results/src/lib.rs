//! Typed result contract. No renderer, engine handles or file formats.
mod batch;

/// A schema-indexed consumer. Borrowed rows never outlive a call.
pub trait Sink {
    fn selected(&self, table: usize) -> bool;

    fn push(&mut self, table: usize, row: &[Cell<'_>]) -> std::io::Result<()>;
}

pub use batch::{Batch, Column, Values};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Bool,
    I64,
    U64,
    F64,
    Utf8,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Field {
    pub name: &'static str,
    pub kind: Kind,
    pub nullable: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Schema {
    pub name: &'static str,
    pub description: &'static str,
    pub version: u16,
    pub columns: Vec<Field>,
    pub key: &'static [&'static str],
    pub requires: &'static [&'static str],
}

#[derive(Clone, Copy, Debug)]
pub enum Cell<'a> {
    Null,
    Bool(bool),
    I64(i64),
    U64(u64),
    F64(f64),
    Text(&'a str),
}

impl Cell<'_> {
    pub fn accepts(self, field: Field) -> bool {
        match self {
            Self::Null => field.nullable,
            Self::Bool(_) => field.kind == Kind::Bool,
            Self::I64(_) => field.kind == Kind::I64,
            Self::U64(_) => field.kind == Kind::U64,
            Self::F64(x) => field.kind == Kind::F64 && x.is_finite(),
            Self::Text(_) => field.kind == Kind::Utf8,
        }
    }
}

#[macro_export]
macro_rules! table {
    ($name:literal,$description:literal,[$($key:ident),+],[$($dep:literal),*],$($column:ident:$kind:ident $( $nullable:literal )?),+ $(,)?) => {
        $crate::Schema {
            name: $name, description: $description, version: 1,
            columns: vec![$($crate::Field { name: stringify!($column), kind: $crate::Kind::$kind,
                nullable: false $( || $nullable )? }),+],
            key: &[$(stringify!($key)),+], requires: &[$($dep),*],
        }
    }
}
