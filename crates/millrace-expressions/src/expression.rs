use millrace_core::InputId;

/// Operands name declarations. Resolution and type checking happen at compilation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Expression {
    Subtract { left: InputId, right: InputId },
}
