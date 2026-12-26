//! Conditional equivalences for named quantitative outputs on successful evaluation.
//! These deductions never replace checked execution or certify totality.
mod affine;
mod derive;
mod domain;
mod facts;

pub use domain::{DomainError, ThresholdDomain, check_definedness};

pub use affine::{AffineBound, Relation};
pub use derive::{
    DerivationRule, DerivationStep, OpenReason, OpenThreshold, ThresholdDerivation, ThresholdError, ThresholdQuery,
    derive_constrained_threshold, derive_threshold,
};
pub use facts::derive_affine;

pub mod sensitivity;
