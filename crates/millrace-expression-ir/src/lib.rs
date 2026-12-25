//! Pure expression definitions. Type inference lives in millrace-type-checker.

mod comparison;
mod expression;

pub use comparison::Comparison;

pub use expression::{BinaryOperator, ExpressionIr, OperandIr};

pub mod routine;

pub mod dynamics;

pub mod market;

pub mod network;
