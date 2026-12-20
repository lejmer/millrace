//! Resolve model bindings, validate expressions and lower them into execution plans.

mod compiler;
mod diagnostic;

pub use compiler::compile;
pub use diagnostic::{CompileError, TypeMismatch};
