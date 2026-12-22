//! Public Rust API for authoring, compiling, running and inspecting economic models.
//!
//! Validation covers only the requested outputs and their dependencies.
//!
//! ```
//! use millrace::{
//!     CompileError, ExecutionPlan, ExpressionId, ExpressionIr, ModelBuilder, ModelIr, RootId,
//!     ValidatedModelSelection, lower_to_execution_plan, validate_outputs,
//! };
//!
//! let mut builder = ModelBuilder::new();
//! let ready = RootId(1);
//! let pending = RootId(2);
//! builder.define_expression(ExpressionId(10), ExpressionIr::One)?;
//! builder.declare_output(ready, ExpressionId(10))?;
//! builder.declare_output(pending, ExpressionId(20))?;
//!
//! let model: ModelIr = builder.into_ir();
//! let selection: ValidatedModelSelection<'_> = validate_outputs(&model, &[ready])?;
//! let plan: ExecutionPlan = lower_to_execution_plan(&selection);
//! assert_eq!(plan.outputs()[0].root, ready);
//! assert!(matches!(
//!     validate_outputs(&model, &[ready, pending]),
//!     Err(CompileError::UnknownExpression { root: RootId(2), expression: ExpressionId(20) })
//! ));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

pub use millrace_assumption_ir::{
    AssumptionCatalogue, AssumptionCategory, AssumptionIr, DuplicateAssumption,
};
pub use millrace_backend::{
    Backend, Column, Destination, EvalError, PrepareError, ScratchLayout, Selection, Target,
};
pub use millrace_compilation::{
    compile_output, compile_outputs, lower_to_execution_plan, validate_outputs,
};
pub use millrace_core::{
    AssumptionId, ColumnId, ExpressionId, InputId, InstanceId, InstrumentId, OperationId, RootId,
};
pub use millrace_diagnostics::{BindingError, CompileError, SemanticError};
pub use millrace_execution_ir::{
    ExecutionPlan, InstanceValidationError, PlanInput, PlanInputSlot, PlanOperand, PlanOperation,
    PlanOutput, PlanStep, PlanStepId,
};
pub use millrace_expression_ir::{BinaryOperator, ExpressionIr, OperandIr};
pub use millrace_model::{DuplicateExpression, DuplicateInput, DuplicateRoot, ModelBuilder};
pub use millrace_model_ir::{InputIr, ModelIr};
pub use millrace_numerics::{ArithmeticError, Rational};
pub use millrace_protocol::{
    Decision, InputRead, OutputColumn, OutputValue, ProjectionError, RESULT_VERSION,
    RealisedOperation, ReplayError, ResultProjection, StepValue, project_results,
};
pub use millrace_runtime::{ActivationError, CommittedBatch, PreparedModel, RunError, Simulation};
pub use millrace_storage::{ColumnData, Population, PopulationError};
pub use millrace_symbols::{
    AssumptionRef, BindingSource, Currency, InputAccess, InputBinding, InputDomainError,
    NumberDomain, QuantityType, ScalarValue, Unit, ValueType,
};
pub use millrace_type_checker::ValidatedModelSelection;
pub use millrace_value_analysis::{ValueFact, ValueFactTable, analyze_values};

pub use millrace_vm::BytecodeBackend;
