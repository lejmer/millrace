//! One-decision, single-intervention experiments on a shared plan.
mod design;
mod pair;

pub use design::{ExperimentDesign, ExperimentError, ExperimentWarning, ValidatedExperiment, validate_experiment};
pub use pair::{PairError, PairedRun, Trial};

pub mod cases;

pub mod dynamics;

pub mod network;

pub mod interventions;

pub mod empirical;

pub mod series;

pub mod comparison;
