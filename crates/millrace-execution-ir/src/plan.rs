use millrace_core::{ColumnId, ExpressionId, InputId, RootId};
use millrace_expression_ir::BinaryOp;
use millrace_symbols::{
    AssumptionRef, Binding, DomainError, QuantityType, Scalar, Source, ValueType,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InputSlot(pub usize);

impl InputSlot {
    pub fn index(self) -> usize {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StepId(pub usize);

impl StepId {
    pub fn index(self) -> usize {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Value {
    Input(InputSlot),
    Result(StepId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlanInput {
    pub id: InputId,
    pub binding: Binding,
    pub assumption: Option<AssumptionRef>,
}

/// A dependency graph, not an eager instruction stream. Begin at each
/// output. Branches demand the guard and only the selected arm per lane.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    Zero(QuantityType),
    One,
    Binary {
        op: BinaryOp,
        left: Value,
        right: Value,
    },
    Floor(Value),
    Branch {
        guard: Value,
        when_true: Value,
        when_false: Value,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Step {
    pub source: ExpressionId,
    pub operation: Operation,
    pub ty: ValueType,
}

/// Publish the named value to this logical destination after evaluation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Output {
    pub root: RootId,
    pub value: StepId,
}

#[derive(Debug, Eq, PartialEq)]
pub struct ExecutionPlan {
    inputs: Box<[PlanInput]>,
    steps: Box<[Step]>,
    outputs: Box<[Output]>,
}

impl ExecutionPlan {
    /// Structural boundary for already typed operations. Operands must
    /// refer to earlier definitions. Economic validation precedes lowering.
    pub fn from_parts(
        inputs: Box<[PlanInput]>,
        steps: Box<[Step]>,
        outputs: Box<[Output]>,
    ) -> Option<Self> {
        if outputs.is_empty() || outputs.iter().any(|out| out.value.index() >= steps.len()) {
            return None;
        }
        for (index, step) in steps.iter().enumerate() {
            let valid = |v| match v {
                Value::Input(slot) => slot.index() < inputs.len(),
                Value::Result(id) => id.index() < index,
            };
            let ok = match step.operation {
                Operation::Zero(_) | Operation::One => true,
                Operation::Binary { left, right, .. } => valid(left) && valid(right),
                Operation::Floor(value) => valid(value),
                Operation::Branch {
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

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    pub fn outputs(&self) -> &[Output] {
        &self.outputs
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InstanceError {
    MissingColumn {
        input: InputId,
        column: ColumnId,
    },
    InvalidValue {
        input: InputId,
        column: ColumnId,
        reason: DomainError,
    },
}

impl ExecutionPlan {
    /// Check a candidate row at binding time. No evaluation or materialisation.
    pub fn validate_instance(
        &self,
        mut read: impl FnMut(ColumnId) -> Option<Scalar>,
    ) -> Result<(), InstanceError> {
        for input in &self.inputs {
            if let Source::Column(column) = input.binding.source {
                let value = read(column).ok_or(InstanceError::MissingColumn {
                    input: input.id,
                    column,
                })?;
                input
                    .binding
                    .check_value(value)
                    .map_err(|reason| InstanceError::InvalidValue {
                        input: input.id,
                        column,
                        reason,
                    })?;
            }
        }
        Ok(())
    }
}
