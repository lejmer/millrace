//! One static study over a bound model. IDs refer to the same snapshot.
use millrace_core::{InputId, RootId};
use millrace_expression_ir::Comparison;
use millrace_source::SourceSpan;
use millrace_symbols::{ScalarValue as Value, Symbol};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Producer {
    Fixed(Value),
    Observation {
        query: std::sync::Arc<crate::data::Lookup>,
        evidence: Option<std::sync::Arc<crate::data::Evidence>>,
    },
    Set(Vec<Value>),
    Interval {
        lo: Value,
        hi: Value,
        inclusive: bool,
    },
    Intervention {
        baseline: Value,
        treatment: Value,
    },
}

impl Producer {
    pub fn resolved_value(&self) -> Option<&Value> {
        match self {
            Self::Fixed(value) => Some(value),
            Self::Observation { evidence: Some(r), .. } => Some(&r.value),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Arm {
    Shared,
    Baseline,
    Treatment,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Read {
    Port(InputId),
    Output(RootId),
    Fixed(Value),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Term {
    pub arm: Arm,
    pub read: Read,
}

impl Term {
    pub fn fixed(v: Value) -> Self {
        Self { arm: Arm::Shared, read: Read::Fixed(v) }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Test {
    pub left: Term,
    pub relation: Comparison,
    pub right: Term,
    pub site: SourceSpan,
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub name: String,
    pub predicate: Test,
    pub revision: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Request {
    Record,
    Derive(InputId),
    Supports,
    Counterexample,
    Prove,
}

#[derive(Clone, Copy, Debug)]
pub struct Obligation {
    pub guard: Option<usize>,
    pub predicate: Test,
    pub post: bool,
    pub mandatory: bool,
}

/// A proof request may belong to either a query or a hypothesis.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Form {
    Experiment,
    Query,
    Hypothesis,
}

#[derive(Clone, Debug)]
pub struct Study {
    pub origins: ObservationOrigins,
    pub samples: crate::data::Samples,
    pub form: Form,
    pub declaration: SourceSpan,
    pub site: SourceSpan,
    pub instance: String,
    pub model: Symbol,
    pub request: Request,
    pub producers: BTreeMap<InputId, (Producer, SourceSpan)>,
    pub records: Vec<(String, Read, SourceSpan)>,
    pub candidates: Vec<Candidate>,
    pub filters: Vec<Test>,
    pub guards: Vec<Test>,
    pub requirements: Vec<Obligation>,
    pub information: Vec<crate::information::Information>,
    pub target: Option<Test>,
    pub inclusions: Vec<(Symbol, SourceSpan)>,
    pub explain: bool,
}

/// Bind source uses before preparation. Sharing a value (including a
/// constant-folded result) does not transfer or erase its dependencies.
#[derive(Clone, Debug)]
pub struct ObservationOrigins(Vec<(InputId, SourceSpan, Arc<crate::data::Lookup>)>);

impl ObservationOrigins {
    pub fn capture(producers: &BTreeMap<InputId, (Producer, SourceSpan)>) -> Self {
        Self(
            producers
                .iter()
                .filter_map(|(&port, (producer, site))| {
                    let Producer::Observation { query, .. } = producer else {
                        return None;
                    };

                    Some((port, *site, query.clone()))
                })
                .collect(),
        )
    }

    pub fn mismatch(&self, study: &Study) -> Option<SourceSpan> {
        for (port, site, original) in &self.0 {
            let Some((Producer::Observation { query, .. }, active)) = study.producers.get(port) else {
                return Some(*site);
            };

            if active != site || !(Arc::ptr_eq(query, original) || query == original) {
                return Some(*site);
            }
        }

        None
    }
}
