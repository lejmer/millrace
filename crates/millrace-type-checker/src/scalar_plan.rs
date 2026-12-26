use crate::binary_result_type;
use millrace_core::ExpressionId;
use millrace_execution_ir::{ExecutionPlan, PlanOperand, PlanOperation};
use millrace_symbols::{QuantityType, Unit, ValueType};

// Public from_parts checks topology only. Reject incompatible operations
// even in a branch which happens to be inactive in the first batch.
pub fn check_scalar_steps(plan: &ExecutionPlan) -> Result<(), ExpressionId> {
    let ty = |operand| match operand {
        PlanOperand::Input(slot) => plan.inputs()[slot.index()].binding.ty,
        PlanOperand::Result(step) => plan.steps()[step.index()].ty,
    };

    for step in plan.steps() {
        let inferred = match step.operation {
            PlanOperation::One => Some(QuantityType::rational(Unit::Scalar).into()),
            PlanOperation::Zero(q) => (!matches!(q.unit, Unit::Price(..) | Unit::SharesPerLot(_))).then_some(q.into()),
            PlanOperation::Binary { op, left, right } => binary_result_type(op, ty(left), ty(right)),
            PlanOperation::Floor(input) => match ty(input) {
                ValueType::Quantity(q) => Some(QuantityType::integer(q.unit).into()),
                ValueType::Boolean => None,
            },
            PlanOperation::Branch { guard, when_true, when_false } => {
                (ty(guard) == ValueType::Boolean && ty(when_true) == ty(when_false)).then_some(ty(when_true))
            }
        };

        if inferred != Some(step.ty) {
            return Err(step.source);
        }
    }

    Ok(())
}
