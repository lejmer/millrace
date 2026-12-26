//! Resolve one model snapshot without changing declarations.

mod resolve;

pub use resolve::{Applicability, ResolvedConstraint, ResolvedInput, resolve_constraint, resolve_input};

pub mod register;
