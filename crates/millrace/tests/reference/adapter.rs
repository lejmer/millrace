//! Plan interpreter for conformance tests only. No bytecode or model-specific logic.
mod prepare;
mod value;

use millrace::{
    ColumnId, ExecutionPlan, InstanceId, PlanOperand, PlanOperation, PlanStepId, RootId, ValueType,
};
use millrace_backend::{
    BatchInputs, BatchOutputs, EvalError, KernelWorker, PreparedProgram, ScratchLayout,
};
use value::Value;

pub struct ScalarBackend;

enum Source {
    Fixed(Value),
    Column(usize),
}

struct ScalarProgram<'p> {
    plan: &'p ExecutionPlan,
    columns: Vec<(ColumnId, ValueType)>,
    sources: Vec<Source>,
    layout: ScratchLayout,
}

impl PreparedProgram for ScalarProgram<'_> {
    fn scratch_layout(&self) -> ScratchLayout {
        self.layout
    }

    fn create_worker(&self) -> Box<dyn KernelWorker + '_> {
        let steps = self.plan.steps().len();
        Box::new(ScalarWorker {
            program: self,
            inputs: vec![Value::Integer(0); self.sources.len()],
            cache: vec![None; steps],
            pending: Vec::with_capacity(steps),
            staged: vec![
                Value::Integer(0);
                self.plan.outputs().len() * self.layout.max_lanes.get()
            ],
        })
    }
}

struct ScalarWorker<'p> {
    program: &'p ScalarProgram<'p>,
    inputs: Vec<Value>,
    cache: Vec<Option<Value>>,
    pending: Vec<PlanStepId>,
    staged: Vec<Value>,
}

impl KernelWorker for ScalarWorker<'_> {
    fn evaluate(
        &mut self,
        batch: BatchInputs<'_>,
        outputs: BatchOutputs<'_, '_>,
    ) -> Result<(), EvalError> {
        self.program.check_layout(batch, &outputs)?;
        let lanes = batch.selection.lane_count();
        for lane in 0..lanes {
            let row = batch
                .selection
                .row(lane)
                .filter(|&i| i < batch.instances.len())
                .ok_or(EvalError::InvalidRow { lane })?;
            let instance = batch.instances[row];
            self.bind(batch, row, instance)?;
            self.cache.fill(None);
            for requirement in self.program.plan.requirements() {
                let millrace::RequirementCondition::Check {
                    guard,
                    left,
                    op,
                    right,
                } = requirement.condition
                else {
                    continue;
                };
                let root = self.program.plan.outputs()[requirement.output].root;
                let mut evaluate = |operand| match operand {
                    PlanOperand::Input(slot) => Ok(self.inputs[slot.index()]),
                    PlanOperand::Result(step) => self.demand(step, instance, root),
                };
                if let Some(g) = guard
                    && matches!(evaluate(g)?, Value::Boolean(false))
                {
                    continue;
                }
                let a = evaluate(left)?;
                let b = match right {
                    Some(v) => evaluate(v)?,
                    None => Value::Boolean(true),
                };
                let holds = match (a, b) {
                    (Value::Boolean(x), Value::Boolean(y)) => x == y,
                    _ => op.holds(a.rational(), b.rational()),
                };
                if !holds {
                    return Err(EvalError::Requirement {
                        row,
                        instance,
                        root,
                        reference: requirement.reference,
                        left: a.scalar(),
                        op,
                        right: b.scalar(),
                    });
                }
            }
            for (index, out) in self.program.plan.outputs().iter().enumerate() {
                let value = self.demand(out.step, instance, out.root)?;
                self.staged[index * lanes + lane] = value;
            }
        }
        // A failure in a later lane must not expose any earlier result.
        for (index, output) in outputs.iter_mut().enumerate() {
            for lane in 0..lanes {
                self.staged[index * lanes + lane].write(&mut output.values, lane);
            }
        }
        Ok(())
    }
}

impl ScalarWorker<'_> {
    fn bind(
        &mut self,
        batch: BatchInputs<'_>,
        row: usize,
        instance: InstanceId,
    ) -> Result<(), EvalError> {
        for (index, source) in self.program.sources.iter().enumerate() {
            self.inputs[index] = match *source {
                Source::Fixed(value) => value,
                Source::Column(slot) => {
                    let input = self.program.plan.inputs()[index];
                    let value = Value::read(batch.columns[slot].values, row, input.binding.ty);
                    input
                        .binding
                        .check_value(value.scalar())
                        .map_err(|reason| EvalError::InvalidInput {
                            instance,
                            input: input.id,
                            reason,
                        })?;
                    value
                }
            };
        }
        Ok(())
    }

    // Suspend the parent on the first missing operand. Each descent goes
    // to an earlier step. Shared expressions run at most once per instance.
    fn read(&mut self, operand: PlanOperand) -> Option<Value> {
        match operand {
            PlanOperand::Input(slot) => Some(self.inputs[slot.index()]),
            PlanOperand::Result(id) => {
                let value = self.cache[id.index()];
                if value.is_none() {
                    self.pending.push(id);
                }
                value
            }
        }
    }

    fn demand(
        &mut self,
        output: PlanStepId,
        instance: InstanceId,
        root: RootId,
    ) -> Result<Value, EvalError> {
        self.pending.clear();
        self.pending.push(output);
        while let Some(&id) = self.pending.last() {
            if self.cache[id.index()].is_some() {
                self.pending.pop();
                continue;
            }
            let step = self.program.plan.steps()[id.index()];
            let value = match step.operation {
                PlanOperation::Zero(_) => Value::number(0, step.ty),
                PlanOperation::One => Value::number(1, step.ty),
                PlanOperation::Floor(input) => {
                    let Some(v) = self.read(input) else { continue };
                    Value::Integer(v.rational().floor())
                }
                PlanOperation::Binary { op, left, right } => {
                    let Some(a) = self.read(left) else { continue };
                    let Some(b) = self.read(right) else { continue };
                    a.binary(op, b).map_err(|reason| EvalError::Arithmetic {
                        expression: step.source,
                        instance,
                        root,
                        reason,
                    })?
                }
                PlanOperation::Branch {
                    guard,
                    when_true,
                    when_false,
                } => {
                    let Some(condition) = self.read(guard) else {
                        continue;
                    };
                    let Value::Boolean(take_true) = condition else {
                        unreachable!("checked guard")
                    };
                    let arm = if take_true { when_true } else { when_false };
                    let Some(value) = self.read(arm) else {
                        continue;
                    };
                    value
                }
            };
            self.cache[id.index()] = Some(value);
            self.pending.pop();
        }
        Ok(self.cache[output.index()].expect("completed root"))
    }
}
