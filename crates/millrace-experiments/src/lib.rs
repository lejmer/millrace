//! Case design, experiments and projections over committed runtime data.
mod design;
mod pair;

pub use design::{ExperimentDesign, ExperimentError, ExperimentWarning, ValidatedExperiment, validate_experiment};
pub use pair::{PairError, PairedRun, Trial};

pub mod cases;

pub mod dynamics;

pub mod network;

pub mod interventions;

pub mod empirical;

pub mod results;

pub mod series;

pub mod comparison;

pub mod pricing;

pub mod estimators;
