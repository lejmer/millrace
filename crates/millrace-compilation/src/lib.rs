//! Orchestrate the semantic passes and execution lowering for one model selection.

mod compilation;

pub use compilation::{compile_output, compile_outputs, compile_schedule, compile_settlement, validate_outputs};
pub use millrace_lowering::{lower_to_execution_plan, lower_to_schedule_plan, lower_to_settlement_plan};
pub use millrace_type_checker::{validate_schedule, validate_settlement};

mod query;

pub use query::{CancellationToken, Query};

pub mod procedure;

pub mod dynamics;
