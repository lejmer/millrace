//! An unresolved physical binding. This layer has no path or provider access.
use millrace_core::ColumnId;
use millrace_source::SourceSpan;
use millrace_symbols::{Symbol, Type};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Role {
    Sequence,
    Event,
    Available,
    Revision,
    Value(ColumnId),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Column {
    pub name: Arc<str>,
    pub physical: Arc<str>,
    pub role: Role,
    pub ty: Type,
    pub site: SourceSpan,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Provider {
    Parquet,
    Csv,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Source {
    pub name: Arc<str>,
    pub schema: Symbol,
    pub arguments: Vec<Type>,
    pub row: Type,
    pub columns: Vec<Column>,
    pub provider: Provider,
    pub location: Arc<str>,
    pub site: SourceSpan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Lookup {
    pub source: Arc<Source>,
    pub column: ColumnId,
    pub decision: u64,
    pub event: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Evidence {
    pub value: millrace_symbols::ScalarValue,
    pub fingerprint: [u8; 32],
    pub event: u64,
    pub sequence: u64,
    pub available: u64,
    pub revision: u32,
}
