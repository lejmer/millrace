//! Stable identities and shared indexing primitives.

mod identity;
mod index;

pub use identity::{
    AssumptionId, ColumnId, ExpressionId, InputId, InstanceId, InstrumentId, OperationId, RootId,
};
pub use index::InlineIndex;
