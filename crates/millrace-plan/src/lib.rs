//! Immutable, backend-independent execution plans and input provenance.

mod builder;
mod plan;

pub use builder::{PlanBuilder, PlanError};
pub use plan::{
    ExecutionPlan, InputSlot, InstanceError, Operation, Output, PlanInput, Step, StepId, Value,
};
