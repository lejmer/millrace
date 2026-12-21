//! Orchestrate the semantic passes and execution lowering for one model selection.

mod compilation;

pub use compilation::{compile_output, compile_outputs, validate_outputs};
pub use millrace_lowering::lower_to_execution_plan;
