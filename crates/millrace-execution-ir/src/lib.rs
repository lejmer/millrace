//! Backend-independent operation layout, output uses and source identities.

mod plan;
mod schedule;

pub use plan::{
    ExecutionPlan, InstanceValidationError, PlanInput, PlanInputSlot, PlanOperand, PlanOperation,
    PlanOutput, PlanStep, PlanStepId,
};
pub use schedule::{DeliveryPlan, SchedulePlan};
