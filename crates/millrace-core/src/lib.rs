//! Stable identities and shared indexing primitives.

mod identity;
mod index;

pub use identity::{
    AssumptionId, ColumnId, ExpressionId, InputId, InstrumentId, OperationId, RootId,
};
pub use index::InlineIndex;
