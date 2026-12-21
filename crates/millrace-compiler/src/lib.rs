//! Resolve bindings and lower selected economic results into one plan.

mod compiler;
mod diagnostic;
mod index;

pub use compiler::{compile, compile_outputs};
pub use diagnostic::CompileError;
