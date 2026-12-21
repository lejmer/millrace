use millrace_core::{Access, DomainError, InputId, QuantityType, RootId, Unit, ValueType};
use millrace_expressions::{BinaryOp, Operand};

use crate::{ExecutionPlan, InputSlot, Operation, Output, PlanInput, Step, StepId, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanError {
    AccessDenied(InputId),
    InvalidInput(InputId, DomainError),
    InvalidReference(Value),
    InvalidGuard(Operand, ValueType),
    BranchTypes(ValueType, ValueType),
    InvalidFloor(ValueType),
    InvalidZero(QuantityType),
    TypeMismatch {
        op: BinaryOp,
        left: (Operand, ValueType),
        right: (Operand, ValueType),
    },
    EmptyOutputs,
}

/// Inputs and dependencies are bound before consumers. Only validated
/// operations receive a slot. The compiler owns stable name resolution.
#[derive(Default)]
pub struct PlanBuilder {
    inputs: Vec<PlanInput>,
    steps: Vec<Step>,
    outputs: Vec<Output>,
}

impl PlanBuilder {
    pub fn with_capacity(inputs: usize, steps: usize, outputs: usize) -> Self {
        Self {
            inputs: Vec::with_capacity(inputs),
            steps: Vec::with_capacity(steps),
            outputs: Vec::with_capacity(outputs),
        }
    }

    pub fn bind(&mut self, input: PlanInput) -> Result<InputSlot, PlanError> {
        if input.binding.access != Access::Readable {
            return Err(PlanError::AccessDenied(input.id));
        }
        input
            .binding
            .validate()
            .map_err(|e| PlanError::InvalidInput(input.id, e))?;
        let slot = InputSlot(self.inputs.len());
        self.inputs.push(input);
        Ok(slot)
    }

    fn describe(&self, value: Value) -> Result<(Operand, ValueType), PlanError> {
        match value {
            Value::Input(slot) => self
                .inputs
                .get(slot.index())
                .map(|input| (Operand::Input(input.id), input.binding.ty)),
            Value::Result(id) => self
                .steps
                .get(id.index())
                .map(|step| (Operand::Result(step.source), step.ty)),
        }
        .ok_or(PlanError::InvalidReference(value))
    }

    fn check(&self, operation: Operation) -> Result<ValueType, PlanError> {
        match operation {
            Operation::Zero(quantity) => {
                if matches!(quantity.unit, Unit::SharesPerLot(_) | Unit::Price(_, _)) {
                    return Err(PlanError::InvalidZero(quantity));
                }
                Ok(quantity.into())
            }
            Operation::One => Ok(QuantityType::rational(Unit::Scalar).into()),
            Operation::Binary { op, left, right } => {
                let left = self.describe(left)?;
                let right = self.describe(right)?;
                op.result_type(left.1, right.1)
                    .ok_or(PlanError::TypeMismatch { op, left, right })
            }
            Operation::Floor(value) => {
                let (_, ty) = self.describe(value)?;
                let ValueType::Quantity(q) = ty else {
                    return Err(PlanError::InvalidFloor(ty));
                };
                Ok(QuantityType::integer(q.unit).into())
            }
            Operation::Branch {
                guard,
                when_true,
                when_false,
            } => {
                let (source, ty) = self.describe(guard)?;
                if ty != ValueType::Boolean {
                    return Err(PlanError::InvalidGuard(source, ty));
                }
                let (_, a) = self.describe(when_true)?;
                let (_, b) = self.describe(when_false)?;
                if a != b {
                    return Err(PlanError::BranchTypes(a, b));
                }
                Ok(a)
            }
        }
    }

    pub fn push(&mut self, source: RootId, operation: Operation) -> Result<StepId, PlanError> {
        let ty = self.check(operation)?;
        let id = StepId(self.steps.len());
        self.steps.push(Step {
            source,
            operation,
            ty,
        });
        Ok(id)
    }

    pub fn output(&mut self, value: StepId) -> Result<(), PlanError> {
        let step = self
            .steps
            .get(value.index())
            .ok_or(PlanError::InvalidReference(Value::Result(value)))?;
        self.outputs.push(Output {
            root: step.source,
            value,
        });
        Ok(())
    }

    pub fn finish(self) -> Result<ExecutionPlan, PlanError> {
        if self.outputs.is_empty() {
            return Err(PlanError::EmptyOutputs);
        }
        Ok(ExecutionPlan {
            inputs: self.inputs.into_boxed_slice(),
            steps: self.steps.into_boxed_slice(),
            outputs: self.outputs.into_boxed_slice(),
        })
    }
}
