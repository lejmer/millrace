//! Establish independent facts before admitting execution checks.
mod bounds;
mod solve;

pub use solve::{RequirementResolution, ResolvedRequirement, solve_requirements, solve_selected};

pub mod finite;
