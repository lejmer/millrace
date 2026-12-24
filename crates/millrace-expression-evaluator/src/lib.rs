//! Demand-driven exact replay of a pure plan for one set of bindings.
pub mod arithmetic;
mod replay;

pub use replay::{Evaluation, ReplayError, evaluate_plan, normalise_input};
