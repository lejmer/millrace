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
    check: Option<Box<CheckPlan>>,
    requirements: Box<[crate::RequirementPlan]>,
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
            check: None,
            requirements: Box::new([]),
        })
    }

    /// Only typed requirements may be attached. Check slots and physical
    /// types even for hosts constructing plans without the Rust frontend.
    pub fn with_requirements(
        mut self,
        requirements: Box<[crate::RequirementPlan]>,
    ) -> Option<Self> {
        if !self.requirements.is_empty() {
            return None;
        }
        for (i, r) in requirements.iter().enumerate() {
            if !r.valid(&self) {
                return None;
            }
            if let crate::RequirementCondition::Shared(first) = r.condition {
                let prior = requirements[..i].get(first)?;
                if r.static_only
                    || prior.reference != r.reference
                    || !matches!(prior.condition, crate::RequirementCondition::Check { .. })
                {
                    return None;
                }
            }
        }
        self.requirements = requirements;
        Some(self)
    }

    pub fn requirements(&self) -> &[crate::RequirementPlan] {
        &self.requirements
    }

    /// Attach a checked schedule without changing the backend's column ABI.
    pub fn with_check(mut self, check: CheckPlan) -> Option<Self> {
        let mut columns = millrace_core::InlineIndex::default();
        let mut reads = check.reads.iter();
        for (i, input) in self.inputs.iter().enumerate() {
            if let BindingSource::Column(column) = input.binding.source {
                if columns.get(column).is_some() {
                    return None;
                }
                columns.insert(column, ());
                let read = reads.next()?;
                if read.input.index() != i
                    || column != read.column
                    || matches!(
                        read.source,
                        millrace_symbols::ObservationSource::PreBalance(_)
                    ) != read.account.is_some()
                {
                    return None;
                }
            }
        }
        if self.outputs.len() != 1 || reads.next().is_some() {
            return None;
        }
        self.check = Some(Box::new(check));
        Some(self)
    }

    /// Compare authored origins across plans whose local account slots may differ.
    pub fn same_observations(&self, other: &Self) -> bool {
        match (self.check(), other.check()) {
            (None, None) => true,
            (Some(p), Some(q)) => {
                (p.reader, p.inbox, p.sender, p.currency)
                    == (q.reader, q.inbox, q.sender, q.currency)
                    && p.reads
                        .iter()
                        .map(|r| (self.inputs()[r.input.index()].id, r.column, r.source))
                        .eq(q
                            .reads
                            .iter()
                            .map(|r| (other.inputs()[r.input.index()].id, r.column, r.source)))
            }
            _ => false,
        }
    }

    pub fn check(&self) -> Option<&CheckPlan> {
        self.check.as_deref()
    }

    /// Retained heap capacity of the plan tables, excluding allocator metadata.
    pub fn allocated_bytes(&self) -> usize {
        size_of_val(self.requirements())
            + size_of_val(self.inputs())
            + size_of_val(self.steps())
            + size_of_val(self.outputs())
            + self
                .check()
                .map_or(0, |c| size_of_val(c) + size_of_val(&*c.reads))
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
    /// Check column domains at binding time. The kernel evaluates deferred
    /// requirements on the actual selected rows at activation.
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

/// One read per distinct physical column in first-use order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReadPlan {
    pub input: PlanInputSlot,
    pub column: ColumnId,
    pub source: millrace_symbols::ObservationSource,
    pub account: Option<crate::AccountSlot>,
}

#[derive(Debug, Eq, PartialEq)]
pub struct CheckPlan {
    pub reader: millrace_core::InstanceId,
    pub inbox: millrace_core::InboxId,
    pub sender: millrace_core::InstanceId,
    pub currency: millrace_symbols::Currency,
    pub reads: Box<[ReadPlan]>,
}
