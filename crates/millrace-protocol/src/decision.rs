use millrace_core::{ColumnId, ExpressionId, InputId, InstanceId, RootId};
use millrace_execution_ir::{PlanInputSlot, PlanOperand, PlanOperation, PlanStepId};
use millrace_expression_evaluator::evaluate_plan;
use millrace_expression_ir::{BinaryOperator, OperandIr};
use millrace_symbols::{AssumptionRef, BindingSource, ScalarValue, ValueType};

use crate::projection::{ProjectionError, ResultProjection, at};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct InputRead {
    pub input: InputId,
    pub assumption: Option<AssumptionRef>,
    /// None denotes a fixed binding.
    pub column: Option<ColumnId>,
    pub ty: ValueType,
    pub value: ScalarValue,
}

/// Ordered operands preserve distinct uses even when both refer to one definition.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum RealisedOperation {
    Zero,
    One,
    Binary {
        op: BinaryOperator,
        left: OperandIr,
        right: OperandIr,
    },
    Floor(OperandIr),
    Branch {
        guard: OperandIr,
        taken: bool,
        selected: OperandIr,
    },
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct StepValue {
    pub expression: ExpressionId,
    pub operation: RealisedOperation,
    pub ty: ValueType,
    pub value: ScalarValue,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct OutputValue {
    pub root: RootId,
    pub expression: ExpressionId,
    pub ty: ValueType,
    pub value: ScalarValue,
}

/// Owned evidence for one occurrence, independent of later commits.
#[derive(Debug, Eq, PartialEq)]
pub struct Decision {
    pub version: u32,
    pub sequence: u64,
    pub position: usize,
    pub instance: InstanceId,
    pub outputs: Vec<OutputValue>,
    pub inputs: Vec<InputRead>,
    pub steps: Vec<StepValue>,
}

impl ResultProjection<'_> {
    /// Replay one position, including all roots. Refuse to explain any
    /// result whose exact value disagrees with the committed output.
    pub fn explain(&self, position: usize) -> Result<Decision, ProjectionError> {
        let instance = *self
            .instances()
            .get(position)
            .ok_or(ProjectionError::UnknownPosition(position))?;
        let plan = self.plan;
        let trace = evaluate_plan(plan, |column| {
            self.batch.input(column).map(|v| at(v, position))
        })
        .map_err(ProjectionError::Replay)?;
        let mut outputs = Vec::with_capacity(plan.outputs().len());
        for (output, source) in self.outputs().zip(plan.outputs()) {
            let value = at(output.values, position);
            if trace.get(PlanOperand::Result(source.step)) != Some(value) {
                return Err(ProjectionError::DivergentOutput(output.root));
            }
            outputs.push(OutputValue {
                root: output.root,
                expression: output.expression,
                ty: output.ty,
                value,
            });
        }
        let mut inputs = Vec::with_capacity(plan.inputs().len());
        for (i, input) in plan.inputs().iter().enumerate() {
            if let Some(value) = trace.get(PlanOperand::Input(PlanInputSlot(i))) {
                let column = match input.binding.source {
                    BindingSource::Column(id) => Some(id),
                    BindingSource::Fixed(_) => None,
                };
                inputs.push(InputRead {
                    input: input.id,
                    assumption: input.assumption,
                    column,
                    ty: input.binding.ty,
                    value,
                });
            }
        }
        let reference = |operand| match operand {
            PlanOperand::Input(slot) => OperandIr::Input(plan.inputs()[slot.index()].id),
            PlanOperand::Result(id) => OperandIr::Expression(plan.steps()[id.index()].source),
        };
        let mut steps = Vec::with_capacity(plan.steps().len());
        for (index, step) in plan.steps().iter().enumerate() {
            let Some(value) = trace.get(PlanOperand::Result(PlanStepId(index))) else {
                continue;
            };
            let operation = match step.operation {
                PlanOperation::Zero(_) => RealisedOperation::Zero,
                PlanOperation::One => RealisedOperation::One,
                PlanOperation::Floor(v) => RealisedOperation::Floor(reference(v)),
                PlanOperation::Binary { op, left, right } => RealisedOperation::Binary {
                    op,
                    left: reference(left),
                    right: reference(right),
                },
                PlanOperation::Branch {
                    guard,
                    when_true,
                    when_false,
                } => {
                    let Some(ScalarValue::Boolean(taken)) = trace.get(guard) else {
                        unreachable!("replayed guard")
                    };
                    let selected = if taken { when_true } else { when_false };
                    RealisedOperation::Branch {
                        guard: reference(guard),
                        taken,
                        selected: reference(selected),
                    }
                }
            };
            steps.push(StepValue {
                expression: step.source,
                operation,
                ty: step.ty,
                value,
            });
        }
        Ok(Decision {
            version: self.version(),
            sequence: self.sequence(),
            position,
            instance,
            outputs,
            inputs,
            steps,
        })
    }
}
