use millrace_core::{ColumnId, ExpressionId, InputId, RootId};
use millrace_expression_ir::BinaryOperator;
use millrace_symbols::{
    AssumptionRef, BindingSource, InputBinding, InputDomainError, QuantityType, ScalarValue,
    ValueType,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlanInputSlot(pub usize);

impl PlanInputSlot {
    pub fn index(self) -> usize {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlanStepId(pub usize);

impl PlanStepId {
    pub fn index(self) -> usize {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanOperand {
    Input(PlanInputSlot),
    Result(PlanStepId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlanInput {
    pub id: InputId,
    pub binding: InputBinding,
    pub assumption: Option<AssumptionRef>,
}

/// A dependency graph, not an eager instruction stream. Begin at each
/// output. Branches demand the guard and only the selected arm per lane.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanOperation {
    Zero(QuantityType),
    One,
    Binary {
        op: BinaryOperator,
        left: PlanOperand,
        right: PlanOperand,
    },
    Floor(PlanOperand),
    Branch {
        guard: PlanOperand,
        when_true: PlanOperand,
        when_false: PlanOperand,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlanStep {
    pub source: ExpressionId,
    pub operation: PlanOperation,
    pub ty: ValueType,
}

/// Publish the named value to this logical destination after evaluation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlanOutput {
    pub root: RootId,
    pub step: PlanStepId,
}

#[derive(Debug, Eq, PartialEq)]
pub struct ExecutionPlan {
    inputs: Box<[PlanInput]>,
    steps: Box<[PlanStep]>,
    outputs: Box<[PlanOutput]>,
}

impl ExecutionPlan {
    /// Structural boundary for already typed operations. Operands must
    /// refer to earlier definitions. Economic validation precedes lowering.
    pub fn from_parts(
        inputs: Box<[PlanInput]>,
        steps: Box<[PlanStep]>,
        outputs: Box<[PlanOutput]>,
    ) -> Option<Self> {
        if outputs.is_empty() || outputs.iter().any(|out| out.step.index() >= steps.len()) {
            return None;
        }
        for (index, step) in steps.iter().enumerate() {
            let valid = |v| match v {
                PlanOperand::Input(slot) => slot.index() < inputs.len(),
                PlanOperand::Result(id) => id.index() < index,
            };
            let ok = match step.operation {
                PlanOperation::Zero(_) | PlanOperation::One => true,
                PlanOperation::Binary { left, right, .. } => valid(left) && valid(right),
                PlanOperation::Floor(value) => valid(value),
                PlanOperation::Branch {
                    guard,
                    when_true,
                    when_false,
                } => valid(guard) && valid(when_true) && valid(when_false),
            };
            if !ok {
                return None;
            }
        }
        Some(Self {
            inputs,
            steps,
            outputs,
        })
    }

    /// Retained heap capacity of the plan tables, excluding allocator metadata.
    pub fn allocated_bytes(&self) -> usize {
        size_of_val(self.inputs()) + size_of_val(self.steps()) + size_of_val(self.outputs())
    }

    pub fn inputs(&self) -> &[PlanInput] {
        &self.inputs
    }

    pub fn steps(&self) -> &[PlanStep] {
        &self.steps
    }

    pub fn outputs(&self) -> &[PlanOutput] {
        &self.outputs
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InstanceValidationError {
    MissingColumn {
        input: InputId,
        column: ColumnId,
    },
    InvalidValue {
        input: InputId,
        column: ColumnId,
        reason: InputDomainError,
    },
}

impl ExecutionPlan {
    /// Check a candidate row at binding time. No evaluation or materialisation.
    pub fn validate_instance(
        &self,
        mut read: impl FnMut(ColumnId) -> Option<ScalarValue>,
    ) -> Result<(), InstanceValidationError> {
        for input in &self.inputs {
            if let BindingSource::Column(column) = input.binding.source {
                let value = read(column).ok_or(InstanceValidationError::MissingColumn {
                    input: input.id,
                    column,
                })?;
                input.binding.check_value(value).map_err(|reason| {
                    InstanceValidationError::InvalidValue {
                        input: input.id,
                        column,
                        reason,
                    }
                })?;
            }
        }
        Ok(())
    }
}
