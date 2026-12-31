//! Compile selected model outputs once and evaluate them across study cases.
//! Workers own activation scratch. The runtime owns execution and atomicity.
mod activation;
pub mod calibration;
pub mod estimation;
pub mod forecast;
mod grid;
pub mod hybrid;
pub mod observations;
mod selection;
pub mod study;

pub use activation::default_inputs;
pub use grid::discover_grid;
pub use selection::{ActivationWorker, Atom, ModelProgram, PreparedActivation, data as value_from_cell};

use millrace_backend::{Backend, EvalError};
use millrace_compilation::{
    compile_output, compile_outputs,
    procedure::{ProcedurePlan, compile_routines},
    validate_outputs,
};
use millrace_core::{InputId, RootId};
use millrace_diagnostics::SourceSpan;
use millrace_execution_ir::ExecutionPlan;
use millrace_expression_ir::{BinaryOperator, ExpressionIr, OperandIr, routine::Data};
use millrace_model_ir::BoundModel;
use millrace_numerics::Rational;
use millrace_runtime::Cell;
use millrace_symbolic_analysis::{DerivationRule, DerivationStep, ThresholdQuery};
use millrace_symbols::{BindingSource, Unit, ValueType};
use millrace_type_checker::RequirementResolution;
use millrace_vm::procedure::{Cause as ProcedureCause, Failure as ProcedureFailure, Limits, Machine};
