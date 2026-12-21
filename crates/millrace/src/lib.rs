//! Public Rust API for authoring, analysing and compiling economic models.

pub use millrace_assumption_ir::{Assumption, Catalogue, Category, DuplicateAssumption};
pub use millrace_compilation::{analyze, compile, compile_outputs, lower};
pub use millrace_core::{
    AssumptionId, ColumnId, ExpressionId, InputId, InstrumentId, OperationId, RootId,
};
pub use millrace_diagnostics::{BindingError, CompileError, SemanticError};
pub use millrace_execution_ir::{
    ExecutionPlan, InputSlot, InstanceError, Operation, Output, PlanInput, Step, StepId, Value,
};
pub use millrace_expression_ir::{BinaryOp, Expression, Operand};
pub use millrace_model::{DuplicateExpression, DuplicateInput, DuplicateRoot, Model};
pub use millrace_model_ir::{Input, ModelIr};
pub use millrace_symbols::{
    Access, AssumptionRef, Binding, Currency, DomainError, NumberDomain, QuantityType, Scalar,
    Source, Unit, ValueType,
};
pub use millrace_type_checker::Validated;
pub use millrace_value_analysis::{Knowledge, ValueFacts, analyze_values};
