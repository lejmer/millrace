//! Execution lowering from a validated semantic snapshot.

mod lower;
mod schedule;

pub use lower::lower_to_execution_plan;
pub use schedule::lower_to_schedule_plan;
