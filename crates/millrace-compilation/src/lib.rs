//! Orchestrate the semantic passes and execution lowering for one model selection.

mod compilation;

pub use compilation::{analyze, compile, compile_outputs};
pub use millrace_lowering::lower;
