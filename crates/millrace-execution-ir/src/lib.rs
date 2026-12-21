//! Backend-independent operation layout, output uses and source identities.

mod plan;

pub use plan::{
    ExecutionPlan, InputSlot, InstanceError, Operation, Output, PlanInput, Step, StepId, Value,
};
