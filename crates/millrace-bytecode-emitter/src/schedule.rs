use millrace_bytecode::{
    BytecodeColumnSlot, BytecodeConstants, BytecodeOutputSlot, BytecodeShape, BytecodeSource,
};
use millrace_execution_ir::{ExecutionPlan, PlanOperand, PlanOperation, PlanStepId};
use millrace_expression_ir::BinaryOperator;
use millrace_symbols::{NumberDomain, ValueType};

use crate::bindings::Bindings;
use crate::{BytecodeEmissionError, slot};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Domain {
    Integer,
    Rational,
    Boolean,
}

impl Domain {
    pub fn of(ty: ValueType) -> Self {
        match ty {
            ValueType::Boolean => Self::Boolean,
            ValueType::Quantity(q) => match q.domain {
                NumberDomain::Integer => Self::Integer,
                NumberDomain::Rational => Self::Rational,
            },
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Location {
    Column(BytecodeColumnSlot),
    Constant(u32),
    Temporary,
    Register(u32),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ScheduledValue {
    pub domain: Domain,
    pub shape: BytecodeShape,
    pub location: Location,
    pub last_read: usize,
}

impl ScheduledValue {
    pub fn column(domain: Domain, slot: BytecodeColumnSlot) -> Self {
        Self {
            domain,
            shape: BytecodeShape::Vector,
            location: Location::Column(slot),
            last_read: 0,
        }
    }

    pub fn constant(domain: Domain, index: u32) -> Self {
        Self {
            domain,
            shape: BytecodeShape::Scalar,
            location: Location::Constant(index),
            last_read: 0,
        }
    }
}

// One ID per scheduled definition. The two arm writes of a branch target
// the same ID. A repeated guarded evaluation gets a fresh ID.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ScheduledValueId(pub usize);

#[derive(Clone, Copy)]
pub(super) enum Action {
    Binary(
        BinaryOperator,
        ScheduledValueId,
        ScheduledValueId,
        ScheduledValueId,
    ),
    Copy(ScheduledValueId, ScheduledValueId),
    Promote(ScheduledValueId, ScheduledValueId),
    Floor(ScheduledValueId, ScheduledValueId),
    BeginIf(ScheduledValueId),
    Else,
    EndIf,
    Store(ScheduledValueId),
    Require(u32, ScheduledValueId, Option<ScheduledValueId>),
}

impl Action {
    // Liveness counts distinct reads. A repeated operand has just one slot to release.
    pub fn reads(self) -> [Option<ScheduledValueId>; 2] {
        match self {
            Self::Require(_, left, right) => [Some(left), right.filter(|&r| r != left)],
            Self::Binary(_, _, left, right) => [Some(left), (left != right).then_some(right)],
            Self::Copy(_, value)
            | Self::Promote(_, value)
            | Self::Floor(_, value)
            | Self::BeginIf(value)
            | Self::Store(value) => [Some(value), None],
            Self::Else | Self::EndIf => [None, None],
        }
    }

    pub fn destination(self) -> Option<ScheduledValueId> {
        match self {
            Self::Binary(_, dst, ..)
            | Self::Copy(dst, _)
            | Self::Promote(dst, _)
            | Self::Floor(dst, _) => Some(dst),
            Self::BeginIf(_) | Self::Else | Self::EndIf | Self::Store(_) | Self::Require(..) => {
                None
            }
        }
    }
}

pub(super) struct Schedule {
    pub actions: Vec<Action>,
    pub sources: Vec<BytecodeSource>,
    pub values: Vec<ScheduledValue>,
    pub constants: BytecodeConstants,
}

impl Schedule {
    fn value(&mut self, value: ScheduledValue) -> ScheduledValueId {
        let id = ScheduledValueId(self.values.len());
        self.values.push(value);
        id
    }

    fn temporary(&mut self, domain: Domain, shape: BytecodeShape) -> ScheduledValueId {
        self.value(ScheduledValue {
            domain,
            shape,
            location: Location::Temporary,
            last_read: 0,
        })
    }

    fn shape(&self, id: ScheduledValueId) -> BytecodeShape {
        self.values[id.0].shape
    }

    fn combined_shape(&self, a: ScheduledValueId, b: ScheduledValueId) -> BytecodeShape {
        if self.shape(a) == BytecodeShape::Scalar && self.shape(b) == BytecodeShape::Scalar {
            BytecodeShape::Scalar
        } else {
            BytecodeShape::Vector
        }
    }
}

enum Task {
    Demand(PlanOperand),
    Compute(PlanStepId),
    Enter(PlanStepId),
    FinishTrue(PlanStepId, usize),
    FinishFalse(PlanStepId, usize, ScheduledValueId),
}

struct Scheduler<'p> {
    plan: &'p ExecutionPlan,
    bindings: Bindings,
    schedule: Schedule,
    limit: usize,
    // The active path inherits all dominating values. Each arm rolls
    // back only the new definitions it made, without cloning the cache.
    visible: Vec<Option<ScheduledValueId>>,
    definitions: Vec<PlanStepId>,
    tasks: Vec<Task>,
}

pub(super) fn schedule_outputs(
    plan: &ExecutionPlan,
    mut bindings: Bindings,
    limit: usize,
) -> Result<Schedule, BytecodeEmissionError> {
    // Reserve the straight-line case. Never reserve a full caller budget.
    let capacity = limit.min(plan.steps().len().saturating_add(plan.outputs().len()));
    bindings.inputs.reserve(capacity);
    let mut scheduler = Scheduler {
        plan,
        schedule: Schedule {
            actions: Vec::with_capacity(capacity),
            sources: Vec::with_capacity(capacity),
            values: std::mem::take(&mut bindings.inputs),
            constants: BytecodeConstants::default(),
        },
        bindings,
        limit,
        visible: vec![None; plan.steps().len()],
        definitions: Vec::with_capacity(plan.steps().len().min(limit)),
        tasks: Vec::new(),
    };
    for (index, requirement) in plan.requirements().iter().enumerate() {
        use millrace_execution_ir::RequirementCondition;
        let RequirementCondition::Check {
            guard, left, right, ..
        } = requirement.condition
        else {
            continue;
        };
        let source = BytecodeSource {
            step: plan.outputs()[requirement.output].step,
            demand: BytecodeOutputSlot(slot(requirement.output)?),
        };
        let checkpoint = if let Some(g) = guard {
            let value = scheduler.evaluate(g, source.demand)?;
            scheduler.push(source, Action::BeginIf(value))?;
            Some(scheduler.definitions.len())
        } else {
            None
        };
        let a = scheduler.evaluate(left, source.demand)?;
        let b = right
            .map(|r| scheduler.evaluate(r, source.demand))
            .transpose()?;
        scheduler.push(source, Action::Require(slot(index)?, a, b))?;
        if let Some(start) = checkpoint {
            scheduler.close_scope(start);
            scheduler.push(source, Action::Else)?;
            scheduler.push(source, Action::EndIf)?;
        }
    }
    for (index, output) in plan.outputs().iter().enumerate() {
        let demand = BytecodeOutputSlot(slot(index)?);
        let value = scheduler.evaluate(PlanOperand::Result(output.step), demand)?;
        scheduler.push(
            BytecodeSource {
                step: output.step,
                demand,
            },
            Action::Store(value),
        )?;
    }
    scheduler.schedule.constants = scheduler.bindings.constants();
    Ok(scheduler.schedule)
}

impl Scheduler<'_> {
    fn evaluate(
        &mut self,
        operand: PlanOperand,
        demand: BytecodeOutputSlot,
    ) -> Result<ScheduledValueId, BytecodeEmissionError> {
        self.tasks.push(Task::Demand(operand));
        while let Some(task) = self.tasks.pop() {
            self.visit(task, demand)?;
        }
        Ok(self.lookup(operand))
    }

    fn push(
        &mut self,
        source: BytecodeSource,
        action: Action,
    ) -> Result<(), BytecodeEmissionError> {
        let pc = self.schedule.actions.len();
        if pc >= self.limit {
            return Err(BytecodeEmissionError::InstructionLimit {
                limit: self.limit,
                source,
            });
        }
        for id in action.reads().into_iter().flatten() {
            self.schedule.values[id.0].last_read = pc;
        }
        self.schedule.actions.push(action);
        self.schedule.sources.push(source);
        Ok(())
    }

    fn lookup(&self, operand: PlanOperand) -> ScheduledValueId {
        match operand {
            PlanOperand::Input(slot) => ScheduledValueId(slot.index()),
            PlanOperand::Result(step) => {
                self.visible[step.index()].expect("operand scheduled in visible scope")
            }
        }
    }

    fn define(&mut self, id: PlanStepId, value: ScheduledValueId) {
        self.visible[id.index()] = Some(value);
        self.definitions.push(id);
    }

    fn close_scope(&mut self, start: usize) {
        for step in self.definitions.drain(start..) {
            self.visible[step.index()] = None;
        }
    }

    fn demand(&mut self, operand: PlanOperand) {
        let PlanOperand::Result(id) = operand else {
            return;
        };
        if self.visible[id.index()].is_some() {
            return;
        }
        match self.plan.steps()[id.index()].operation {
            PlanOperation::Branch { guard, .. } => {
                self.tasks.push(Task::Enter(id));
                self.tasks.push(Task::Demand(guard));
            }
            PlanOperation::Binary { left, right, .. } => {
                self.tasks.push(Task::Compute(id));
                self.tasks.push(Task::Demand(right));
                self.tasks.push(Task::Demand(left));
            }
            PlanOperation::Floor(value) => {
                self.tasks.push(Task::Compute(id));
                self.tasks.push(Task::Demand(value));
            }
            PlanOperation::Zero(_) | PlanOperation::One => self.tasks.push(Task::Compute(id)),
        }
    }

    fn visit(
        &mut self,
        task: Task,
        demand: BytecodeOutputSlot,
    ) -> Result<(), BytecodeEmissionError> {
        let source = |step| BytecodeSource { step, demand };
        match task {
            Task::Demand(operand) => self.demand(operand),
            Task::Compute(id) => self.compute(source(id))?,
            Task::Enter(id) => {
                let PlanOperation::Branch {
                    guard, when_true, ..
                } = self.plan.steps()[id.index()].operation
                else {
                    unreachable!("only a branch opens a scope")
                };
                self.push(source(id), Action::BeginIf(self.lookup(guard)))?;
                self.tasks
                    .push(Task::FinishTrue(id, self.definitions.len()));
                self.tasks.push(Task::Demand(when_true));
            }
            Task::FinishTrue(id, start) => {
                let step = self.plan.steps()[id.index()];
                let PlanOperation::Branch {
                    guard,
                    when_true,
                    when_false,
                } = step.operation
                else {
                    unreachable!("scheduled branch")
                };
                let value = self.lookup(when_true);
                let shape = self.schedule.combined_shape(self.lookup(guard), value);
                let dst = self.schedule.temporary(Domain::of(step.ty), shape);
                self.push(source(id), Action::Copy(dst, value))?;
                self.close_scope(start);
                self.push(source(id), Action::Else)?;
                self.tasks.push(Task::FinishFalse(id, start, dst));
                self.tasks.push(Task::Demand(when_false));
            }
            Task::FinishFalse(id, start, dst) => {
                let PlanOperation::Branch { when_false, .. } =
                    self.plan.steps()[id.index()].operation
                else {
                    unreachable!("scheduled branch")
                };
                let value = self.lookup(when_false);
                // Both copies refer to this ID. Finalise its shape before
                // allocation, including a vector appearing only in the else arm.
                self.schedule.values[dst.0].shape = self.schedule.combined_shape(dst, value);
                self.push(source(id), Action::Copy(dst, value))?;
                self.close_scope(start);
                self.push(source(id), Action::EndIf)?;
                self.define(id, dst);
            }
        }
        Ok(())
    }

    fn promote(
        &mut self,
        source: BytecodeSource,
        value: ScheduledValueId,
    ) -> Result<ScheduledValueId, BytecodeEmissionError> {
        if self.schedule.values[value.0].domain != Domain::Integer {
            return Ok(value);
        }
        let dst = self
            .schedule
            .temporary(Domain::Rational, self.schedule.shape(value));
        self.push(source, Action::Promote(dst, value))?;
        Ok(dst)
    }

    fn compute(&mut self, source: BytecodeSource) -> Result<(), BytecodeEmissionError> {
        let step = self.plan.steps()[source.step.index()];
        let domain = Domain::of(step.ty);
        let dst = match step.operation {
            PlanOperation::Zero(_) | PlanOperation::One => {
                let n = i64::from(step.operation == PlanOperation::One);
                if matches!(step.operation, PlanOperation::Zero(q) if step.ty != q.into())
                    || (n == 1 && domain != Domain::Rational)
                {
                    return Err(BytecodeEmissionError::InvalidSignature(source));
                }
                let index = self.bindings.integer_literal(domain, n)?;
                let value = self.schedule.value(ScheduledValue::constant(domain, index));
                let dst = self.schedule.temporary(domain, BytecodeShape::Scalar);
                self.push(source, Action::Copy(dst, value))?;
                dst
            }
            PlanOperation::Floor(input) => {
                let value = self.lookup(input);
                let dst = self.schedule.temporary(domain, self.schedule.shape(value));
                self.push(source, Action::Floor(dst, value))?;
                dst
            }
            PlanOperation::Binary { op, left, right } => {
                let mut a = self.lookup(left);
                let mut b = self.lookup(right);
                let mixed_product = op == BinaryOperator::Multiply
                    && (self.schedule.values[a.0].domain == Domain::Rational
                        || self.schedule.values[b.0].domain == Domain::Rational);
                if op == BinaryOperator::Divide || mixed_product {
                    a = self.promote(source, a)?;
                    b = self.promote(source, b)?;
                }
                let dst = self
                    .schedule
                    .temporary(domain, self.schedule.combined_shape(a, b));
                self.push(source, Action::Binary(op, dst, a, b))?;
                dst
            }
            PlanOperation::Branch { .. } => unreachable!("branch has its own continuation"),
        };
        self.define(source.step, dst);
        Ok(())
    }
}
