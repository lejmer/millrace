//! Public Rust API for authoring and compiling economic models.

pub use millrace_assumptions::{Assumption, Catalogue, Category, DuplicateAssumption};
pub use millrace_compiler::{CompileError, compile, compile_outputs};
pub use millrace_core::{
    Access, AssumptionId, AssumptionRef, Binding, ColumnId, Currency, DomainError, InputId,
    InstrumentId, NumberDomain, OperationId, QuantityType, RootId, Scalar, Source, Unit, ValueType,
};
pub use millrace_expressions::{BinaryOp, Expression, Operand};
pub use millrace_model::{DuplicateInput, DuplicateRoot, Input, Model};
pub use millrace_plan::{
    ExecutionPlan, InputSlot, InstanceError, Operation, Output, PlanError, PlanInput, Step, StepId,
    Value,
};
