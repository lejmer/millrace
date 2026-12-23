//! Stable identities and shared indexing primitives.

mod identity;
mod index;

pub use identity::{
    AccountId, AssumptionId, ClaimId, ColumnId, DeliveryId, ExpressionId, InboxId, InputId,
    InstanceId, InstrumentId, OccurrenceId, OperationId, RootId,
};
pub use index::InlineIndex;
