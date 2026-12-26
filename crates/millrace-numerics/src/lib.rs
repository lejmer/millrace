//! Bounded exact primitives shared by execution backends.
mod decimal;
mod rational;

pub use rational::{ArithmeticError, Rational};

mod number;

pub use number::{Fault, Number};

mod array;

pub use array::{Array, Product, Shape};

mod solve;

pub use solve::{Certificate, Factor, Method, Solution, SolveBudget};

pub mod market;

pub mod statistics;
