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

/// Addressing is explicit, so selection order and repeated demands never
/// affect the primitive returned at a site.
pub fn model_draw(
    root: millrace_symbols::dynamics::Realisation,
    occurrence: u64,
    draw: millrace_execution_ir::dynamics::DrawPort,
    bounds: Option<(i64, i64)>,
) -> Option<millrace_expression_ir::routine::Data> {
    use millrace_numerics::Number;
    use millrace_symbols::dynamics::Value;

    let stream = millrace_stochastic::Stream::occurrence(root, 0, draw.site, draw.shared);

    let value = match stream.primitive(occurrence, draw.source.resolve(bounds)?).ok()? {
        Value::Real(x) => Number::Real(x),
        Value::Int(i) => Number::Int(i),
        _ => return None,
    };

    Some(millrace_expression_ir::routine::Data::Num(value))
}
