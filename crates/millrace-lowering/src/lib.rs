//! Execution lowering from a validated semantic snapshot.

mod lower;

pub use lower::lower_to_execution_plan;
