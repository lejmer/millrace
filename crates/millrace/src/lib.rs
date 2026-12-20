//! Author and compile economic models without selecting an execution backend.

mod compiler;
mod model;

pub use compiler::CompileError;
pub use millrace_plan::{
    Currency, ExecutionPlan, Input, InputId, InputSlot, InstrumentId, NumberDomain, Operation,
    QuantityType, RootId, TypeMismatch, Unit,
};
pub use model::{DuplicateInput, Model};
