use millrace_core::{
    AssumptionRef, Binding, ColumnId, DomainError, InputId, QuantityType, RootId, Scalar, Source,
    ValueType,
};
use millrace_expressions::BinaryOp;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InputSlot(pub(crate) usize);

impl InputSlot {
    pub fn index(self) -> usize {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StepId(pub(crate) usize);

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
    pub source: RootId,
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
    pub(crate) inputs: Box<[PlanInput]>,
    pub(crate) steps: Box<[Step]>,
    pub(crate) outputs: Box<[Output]>,
}

impl ExecutionPlan {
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
