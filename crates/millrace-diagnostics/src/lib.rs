//! Stable semantic diagnostics shared by the analysis passes.

mod diagnostic;

pub use diagnostic::{BindingError, CompileError, SemanticError};
