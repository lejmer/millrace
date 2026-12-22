//! One prepared model can serve multiple independent simulation runs.

mod activation;
mod model;

pub use activation::{ActivationError, CommittedBatch, Simulation};
pub use model::{PreparedModel, RunError};
