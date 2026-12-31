//! Bounded exact primitives shared by execution backends.
pub use millrace_rational::{ArithmeticError, Rational};

pub use libm::erfc;

mod grid;
mod number;

pub use grid::Rounding;

pub use number::{Fault, Number};

mod array;

pub use array::{Array, Product, Shape};

mod solve;

pub use solve::{Certificate, Factor, Method, Solution, SolveBudget};

pub mod market;

pub mod statistics;

pub mod tolerance;
