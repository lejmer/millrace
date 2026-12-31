//! An unresolved physical binding. This layer has no path or provider access.
use millrace_core::ColumnId;
use millrace_source::SourceSpan;
use millrace_symbols::{Symbol, Type};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Immutable preparation evidence behind an ordered stream of route
/// deliveries. Field positions correspond to the checked wire schema.
#[derive(Clone, Debug, serde::Serialize)]
pub struct StreamPin {
    pub snapshot: [u8; 32],
    pub authority: [u8; 32],
    pub entity: u64,
    pub route: usize,
    pub events: std::ops::Range<u64>,
    pub deliveries: std::ops::Range<millrace_symbols::dynamics::Time>,
    pub columns: Vec<u64>,
}

pub type Samples = BTreeMap<Arc<str>, BTreeMap<Arc<str>, Arc<Partition>>>;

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
    pub encoding: Option<Arc<millrace_symbols::Encoding>>,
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

#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// Checked construction for the payload, omitted for unconstrained rows.
    pub validator: Option<Arc<millrace_expression_ir::routine::Routines>>,
    pub name: Arc<str>,
    pub schema: Symbol,
    pub arguments: Vec<Type>,
    pub row: Type,
    pub columns: Vec<Column>,
    pub provider: Provider,
    pub frequency: millrace_symbols::time::Frequency,
    pub location: Arc<str>,
    pub site: SourceSpan,
}

impl Source {
    pub fn view_schema(&self) -> Arc<millrace_symbols::Schema> {
        millrace_symbols::Schema {
            identity: Some(self.schema.qualified().into()),
            arguments: self.arguments.clone().into(),
            payload: self.row.clone(),
        }
        .into()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lookup {
    pub partition: Option<Arc<Partition>>,
    pub source: Arc<Source>,
    pub column: Option<ColumnId>,
    pub decision: u64,
    pub event: Option<u64>,
    pub selector: millrace_expression_ir::routine::Routines,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Evidence {
    /// Includes selector, schema, revision, partition and knowledge cutoff.
    /// Even an empty read is evidence about this precise query.
    pub query: Arc<Lookup>,
    pub value: millrace_symbols::ScalarValue,
    pub fingerprint: [u8; 32],
    pub observations: Arc<[Vintage]>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Vintage {
    pub event: u64,
    pub sequence: u64,
    pub available: u64,
    pub revision: u64,
}

/// Half-open selection. Names remain distinct even when roles repeat.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Purpose {
    Training,
    Validation,
    Holdout,
}

impl Purpose {
    pub fn name(self) -> &'static str {
        match self {
            Self::Training => "training",
            Self::Validation => "validation",
            Self::Holdout => "holdout",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Partition {
    pub source: Arc<Source>,
    pub sample: Arc<str>,
    pub name: Arc<str>,
    pub purpose: Purpose,
    pub start: u64,
    pub end: u64,
    pub site: SourceSpan,
}

impl Partition {
    pub fn interval(&self) -> Option<std::ops::Range<millrace_symbols::time::Rational>> {
        let clock = self.source.frequency;

        Some(clock.elapsed(self.start)?..clock.elapsed(self.end)?)
    }

    /// Compare logical targets, ignoring the provider, vintage and file path.
    pub fn overlaps(&self, other: &Self) -> bool {
        self.source.schema == other.source.schema
            && self.source.arguments == other.source.arguments
            && match (self.interval(), other.interval()) {
                (Some(a), Some(b)) => a.start < b.end && b.start < a.end,
                _ => true,
            }
    }
}
