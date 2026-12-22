//! Versioned projections of committed decisions. No transport or VM dependency.
mod decision;
mod json;
mod projection;

pub use decision::{Decision, InputRead, OutputValue, RealisedOperation, StepValue};
pub use millrace_expression_evaluator::ReplayError;
pub use projection::{
    OutputColumn, ProjectionError, RESULT_VERSION, ResultProjection, project_results,
};
