//! Bound information predicates. Provenance is distinct from numeric operands.
use crate::study::Term;
use millrace_core::InputId;
use millrace_source::SourceSpan;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin {
    Source(SourceSpan),
    Partition(SourceSpan),
    Port(InputId),
}

#[derive(Clone, Debug)]
pub enum Restriction {
    Depends(Origin),
    Only(Vec<Origin>),
    Available(millrace_symbols::time::Rational),
}

#[derive(Clone, Debug)]
pub struct Information {
    pub term: Term,
    pub restriction: Restriction,
    pub negated: bool,
    pub guard: Option<usize>,
    pub post: bool,
    pub mandatory: bool,
    pub site: SourceSpan,
}
