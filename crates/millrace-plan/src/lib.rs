//! Shared quantity types and validated, backend-independent execution plans.

mod identity;
mod plan;
mod quantity;

pub use identity::{InputId, InstrumentId, RootId};
pub use plan::{ExecutionPlan, Input, InputSlot, Operation, TypeMismatch};
pub use quantity::{Currency, NumberDomain, QuantityType, Unit};
