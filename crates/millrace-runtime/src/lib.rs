//! One prepared model can serve multiple independent simulation runs.

mod activation;
mod model;
mod queue;

pub use activation::{ActivationError, CommittedBatch, Simulation};
pub use model::{PreparedModel, RunError};
pub use queue::{EventBatch, EventQueue, StagedBatch};
