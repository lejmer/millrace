//! Public Rust API for authoring and compiling economic models.

pub use millrace_compiler::{CompileError, TypeMismatch, compile};
pub use millrace_core::{
    Currency, InputId, InstrumentId, NumberDomain, QuantityType, RootId, Unit,
};
pub use millrace_expressions::Expression;
pub use millrace_model::{DuplicateInput, DuplicateRoot, Input, Model};
pub use millrace_plan::{ExecutionPlan, InputSlot, Operation};
