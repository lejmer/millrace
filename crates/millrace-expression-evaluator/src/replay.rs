use millrace_core::{ColumnId, ExpressionId, InputId};
use millrace_execution_ir::{ExecutionPlan, PlanInput, PlanOperand, PlanOperation};
use millrace_numerics::ArithmeticError;
use millrace_symbols::{BindingSource, InputDomainError, ScalarValue};

use crate::arithmetic::{binary, normalise, rational};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayError {
    Requirement(millrace_core::RootId, millrace_symbols::AssumptionRef),
    MissingColumn(ColumnId),
    InvalidInput(InputId, InputDomainError),
    Arithmetic(ExpressionId, ArithmeticError),
}

/// Dense tables indexed by this plan only. Unused operands stay absent.
#[derive(Default)]
pub struct Evaluation {
    inputs: Vec<Option<ScalarValue>>,
    steps: Vec<Option<ScalarValue>>,
}

impl Evaluation {
    pub fn get(&self, operand: PlanOperand) -> Option<ScalarValue> {
        match operand {
            PlanOperand::Input(slot) => self.inputs[slot.index()],
            PlanOperand::Result(step) => self.steps[step.index()],
        }
    }
}

/// Validate and canonicalise one assignment without executing an expression.
/// A checked rational has a positive denominator and reduction cannot overflow.
pub fn normalise_input(input: &PlanInput, value: ScalarValue) -> Result<ScalarValue, ReplayError> {
    input
        .binding
        .check_value(value)
        .map_err(|e| ReplayError::InvalidInput(input.id, e))?;
    Ok(normalise(value, input.binding.ty).expect("validated input domain"))
}

/// Follow actual uses from every output of an already checked plan.
/// The caller supplies committed values. Domain validation during activation
/// does not make an untaken arm a dependency of the decision.
pub fn evaluate_plan(
    plan: &ExecutionPlan,
    read: impl FnMut(ColumnId) -> Option<ScalarValue>,
) -> Result<Evaluation, ReplayError> {
    let mut scratch = ReplayScratch::default();
    scratch.evaluate(plan, read)?;
    Ok(scratch.trace)
}

/// One reusable replay stack and value table. No trace survives a new
/// evaluation through this API, including after an aborted traversal.
#[derive(Default)]
pub struct ReplayScratch {
    trace: Evaluation,
    pending: Vec<millrace_execution_ir::PlanStepId>,
}

impl ReplayScratch {
    pub fn evaluate(
        &mut self,
        plan: &ExecutionPlan,
        mut read: impl FnMut(ColumnId) -> Option<ScalarValue>,
    ) -> Result<&Evaluation, ReplayError> {
        let Self { trace, pending } = self;
        trace.inputs.clear();
        trace.inputs.resize(plan.inputs().len(), None);
        trace.steps.clear();
        trace.steps.resize(plan.steps().len(), None);
        pending.clear();
        pending.reserve(plan.steps().len());
        let mut load = |trace: &mut Evaluation,
                        slot: millrace_execution_ir::PlanInputSlot|
         -> Result<ScalarValue, ReplayError> {
            if let Some(value) = trace.inputs[slot.index()] {
                return Ok(value);
            }
            let input = plan.inputs()[slot.index()];
            let value = match input.binding.source {
                BindingSource::Column(col) => read(col).ok_or(ReplayError::MissingColumn(col))?,
                BindingSource::Fixed(v) => v,
            };
            let value = normalise_input(&input, value)?;
            trace.inputs[slot.index()] = Some(value);
            Ok(value)
        };
        let mut evaluate = |operand: PlanOperand| -> Result<ScalarValue, ReplayError> {
            match operand {
                PlanOperand::Input(slot) => return load(trace, slot),
                PlanOperand::Result(step) => pending.push(step),
            }
            while let Some(&id) = pending.last() {
                if trace.steps[id.index()].is_some() {
                    pending.pop();
                    continue;
                }
                let step = plan.steps()[id.index()];
                let error = |e| ReplayError::Arithmetic(step.source, e);
                // Defer this step on its first missing predecessor. Each descent
                // strictly decreases the step index, even on a deeply shared DAG.
                let mut demand = |operand| -> Result<Option<ScalarValue>, ReplayError> {
                    if let Some(value) = trace.get(operand) {
                        return Ok(Some(value));
                    }
                    match operand {
                        PlanOperand::Result(child) => {
                            pending.push(child);
                            Ok(None)
                        }
                        PlanOperand::Input(slot) => load(trace, slot).map(Some),
                    }
                };
                let value = match step.operation {
                    PlanOperation::One => {
                        normalise(ScalarValue::Integer(1), step.ty).map_err(error)?
                    }
                    PlanOperation::Zero(_) => {
                        normalise(ScalarValue::Integer(0), step.ty).map_err(error)?
                    }
                    PlanOperation::Floor(v) => {
                        let Some(v) = demand(v)? else { continue };
                        ScalarValue::Integer(rational(v).map_err(error)?.floor())
                    }
                    PlanOperation::Binary { op, left, right } => {
                        let Some(a) = demand(left)? else { continue };
                        let Some(b) = demand(right)? else { continue };
                        binary(op, a, b).map_err(error)?
                    }
                    PlanOperation::Branch {
                        guard,
                        when_true,
                        when_false,
                    } => {
                        let Some(condition) = demand(guard)? else {
                            continue;
                        };
                        let ScalarValue::Boolean(take_true) = condition else {
                            unreachable!("checked guard")
                        };
                        let selected = if take_true { when_true } else { when_false };
                        let Some(chosen) = demand(selected)? else {
                            continue;
                        };
                        chosen
                    }
                };
                trace.steps[id.index()] = Some(value);
                pending.pop();
            }
            Ok(trace.get(operand).expect("demanded value"))
        };
        for r in plan.requirements() {
            let millrace_execution_ir::RequirementCondition::Check {
                guard,
                left,
                op,
                right,
            } = r.condition
            else {
                continue;
            };
            if let Some(g) = guard
                && evaluate(g)? == ScalarValue::Boolean(false)
            {
                continue;
            }
            let a = evaluate(left)?;
            let b = match right {
                Some(value) => evaluate(value)?,
                None => ScalarValue::Boolean(true),
            };
            if !crate::arithmetic::compare(op, a, b) {
                return Err(ReplayError::Requirement(
                    plan.outputs()[r.output].root,
                    r.reference,
                ));
            }
        }
        for output in plan.outputs() {
            evaluate(PlanOperand::Result(output.step))?;
        }
        Ok(trace)
    }
}
