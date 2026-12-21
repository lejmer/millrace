//! Backend-independent operation layout, output uses and source identities.

mod plan;

pub use plan::{
    ExecutionPlan, InstanceValidationError, PlanInput, PlanInputSlot, PlanOperand, PlanOperation,
    PlanOutput, PlanStep, PlanStepId,
};
