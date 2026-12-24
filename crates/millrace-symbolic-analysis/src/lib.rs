//! Conditional equivalences for named quantitative outputs on successful evaluation.
//! These deductions never replace checked execution or certify totality.
mod affine;
mod derive;
mod facts;

pub use affine::{AffineBound, Relation};
pub use derive::{
    DerivationRule, DerivationStep, OpenReason, ThresholdDerivation, ThresholdError,
    ThresholdQuery, derive_threshold,
};
