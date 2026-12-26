//! One prepared model can serve multiple independent simulation runs.

mod activation;
mod model;
pub mod parallel;
pub mod partitions;
mod queue;
mod replay;
mod settlement;

pub use replay::{
    BranchPoint, Checkpoint, CheckpointError, CheckpointManifest, CommitDifference, Difference, InboxDifference,
    NumericalBinding, PaymentDecision, RecordedAttempt, ReplayContext, ReplayRevision, ReplayRun, TraceCommit,
    TraceCursor,
};

pub use activation::{ActivationError, CommittedBatch, Simulation};
pub use model::{PreparedModel, RunError};
pub use queue::{EventBatch, EventQueue, StagedBatch};
pub use settlement::{
    CheckedSettlement, RecipientView, SettlementAttempt, SettlementBatch, SettlementInbox, SettlementRun,
};

mod single;

pub use single::{Activation, Cell, SingleError, SingleWorker};

pub mod dynamics;

mod market;
