//! Checked fractions for unit algebra and exact numeric values.
#[cfg(feature = "decimal")]
mod decimal;
mod rational;

pub use rational::{ArithmeticError, Rational};
