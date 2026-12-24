use millrace_expression_ir::Comparison;
use millrace_symbols::{AssumptionRef, ValueType};

use crate::{ExecutionPlan, PlanOperand};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RequirementPlan {
    pub output: usize,
    pub reference: AssumptionRef,
    pub static_only: bool,
    pub condition: RequirementCondition,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequirementCondition {
    Inactive,
    Proven,
    /// Another output already requires this exact revision on the same row.
    Shared(usize),
    Check {
        guard: Option<PlanOperand>,
        left: PlanOperand,
        op: Comparison,
        /// A missing operand denotes Boolean truth.
        right: Option<PlanOperand>,
    },
}

impl RequirementPlan {
    pub(super) fn valid(&self, plan: &ExecutionPlan) -> bool {
        if self.output >= plan.outputs().len() {
            return false;
        }
        let RequirementCondition::Check {
            guard,
            left,
            op,
            right,
        } = self.condition
        else {
            return true;
        };
        let ty = |v| match v {
            PlanOperand::Input(slot) => plan.inputs().get(slot.index()).map(|x| x.binding.ty),
            PlanOperand::Result(step) => plan.steps().get(step.index()).map(|x| x.ty),
        };
        if self.static_only || guard.is_some_and(|g| ty(g) != Some(ValueType::Boolean)) {
            return false;
        }
        let Some(a) = ty(left) else {
            return false;
        };
        let b = right.map_or(Some(ValueType::Boolean), ty);
        b == Some(a) && (a != ValueType::Boolean || op == Comparison::Equal)
    }
}
