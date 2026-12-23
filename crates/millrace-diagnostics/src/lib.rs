//! Stable semantic diagnostics shared by the analysis passes.

mod diagnostic;
mod schedule;

pub use diagnostic::{BindingError, CompileError, SemanticError};
pub use schedule::ScheduleError;
