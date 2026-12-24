use millrace_bytecode::BytecodeProgram;
use millrace_execution_ir::{PlanOperand, PlanOperation, PlanStepId};

use crate::cursor::Cursor;
use crate::value::{self, Domain, Slot, Value};
use crate::{BytecodeVerificationError, BytecodeViolation as Violation};

pub(super) fn verify(program: &BytecodeProgram<'_>) -> Result<usize, BytecodeVerificationError> {
    let mut check = Check {
        cursor: Cursor::new(program),
        inputs: value::inputs(program.plan())?,
        visible: vec![None; program.plan().steps().len()],
        definitions: Vec::new(),
        tasks: Vec::new(),
        depth: 0,
        max_depth: 0,
    };
    check.outputs().map_err(|reason| {
        let instruction = check.cursor.pc;
        BytecodeVerificationError::Instruction {
            instruction,
            source: program.sources().get(instruction).copied(),
            reason,
        }
    })?;
    Ok(check.max_depth)
}

struct Check<'a> {
    cursor: Cursor<'a>,
    inputs: Vec<Value>,
    visible: Vec<Option<Value>>,
    definitions: Vec<PlanStepId>,
    tasks: Vec<Task>,
    depth: usize,
    max_depth: usize,
}

enum Task {
    Require(PlanOperand),
    Evaluate(PlanStepId),
    FinishArm {
        id: PlanStepId,
        checkpoint: usize,
        start: usize,
        first: Option<Slot>,
        vector: bool,
    },
}

impl Check<'_> {
    fn evaluate(&mut self, operand: PlanOperand) -> Result<Value, Violation> {
        self.tasks.push(Task::Require(operand));
        while let Some(task) = self.tasks.pop() {
            self.visit(task)?;
        }
        Ok(self.lookup(operand))
    }

    fn outputs(&mut self) -> Result<(), Violation> {
        let plan = self.cursor.program.plan();
        for (index, r) in plan.requirements().iter().enumerate() {
            let millrace_execution_ir::RequirementCondition::Check {
                guard, left, right, ..
            } = r.condition
            else {
                continue;
            };
            self.cursor.output = r.output;
            let step = plan.outputs()[r.output].step;
            let checkpoint = if let Some(g) = guard {
                let value = self.evaluate(g)?;
                self.cursor.begin(step, value)?;
                self.depth += 1;
                self.max_depth = self.max_depth.max(self.depth);
                Some(self.definitions.len())
            } else {
                None
            };
            let a = self.evaluate(left)?;
            let b = right.map(|v| self.evaluate(v)).transpose()?;
            self.cursor.require(step, index, a, b)?;
            if let Some(start) = checkpoint {
                self.cursor.end_requirement(step)?;
                for local in self.definitions.drain(start..) {
                    self.visible[local.index()] = None;
                }
                self.depth -= 1;
            }
        }

        for (index, output) in self.cursor.program.plan().outputs().iter().enumerate() {
            self.cursor.output = index;
            let root = PlanOperand::Result(output.step);
            let value = self.evaluate(root)?;
            self.cursor.store(output.step, value)?;
        }
        if self.cursor.pc != self.cursor.program.instructions().len() {
            return Err(Violation::TrailingInstruction);
        }
        Ok(())
    }

    fn lookup(&self, operand: PlanOperand) -> Value {
        match operand {
            PlanOperand::Input(slot) => self.inputs[slot.index()],
            PlanOperand::Result(id) => {
                self.visible[id.index()].expect("required dependency visited")
            }
        }
    }

    fn define(&mut self, id: PlanStepId, value: Value) {
        self.visible[id.index()] = Some(value);
        self.definitions.push(id);
    }

    // Follow plan demands independently of the instruction source map.
    // In particular a trapping arm expression cannot move before its guard.
    fn visit(&mut self, task: Task) -> Result<(), Violation> {
        let steps = self.cursor.program.plan().steps();
        match task {
            Task::Require(PlanOperand::Input(_)) => {}
            Task::Require(PlanOperand::Result(id)) => {
                if self.visible[id.index()].is_some() {
                    return Ok(());
                }
                self.tasks.push(Task::Evaluate(id));
                match steps[id.index()].operation {
                    PlanOperation::Binary { left, right, .. } => {
                        self.tasks.push(Task::Require(right));
                        self.tasks.push(Task::Require(left));
                    }
                    PlanOperation::Floor(value) => self.tasks.push(Task::Require(value)),
                    PlanOperation::Branch { guard, .. } => self.tasks.push(Task::Require(guard)),
                    PlanOperation::Zero(_) | PlanOperation::One => {}
                }
            }
            Task::Evaluate(id) => {
                let step = steps[id.index()];
                let result = match step.operation {
                    PlanOperation::Zero(q) => {
                        if step.ty != q.into() {
                            return Err(Violation::WrongDomain);
                        }
                        let zero = match Domain::of(step.ty) {
                            Domain::Integer => Value::Integer(0),
                            Domain::Rational => Value::Rational(0.into()),
                            Domain::Boolean => return Err(Violation::WrongDomain),
                        };
                        self.cursor.copy(id, zero)?
                    }
                    PlanOperation::One => self.cursor.copy(id, Value::Rational(1.into()))?,
                    PlanOperation::Floor(input) => self.cursor.floor(id, self.lookup(input))?,
                    PlanOperation::Binary { op, left, right } => {
                        self.cursor
                            .binary(id, op, self.lookup(left), self.lookup(right))?
                    }
                    PlanOperation::Branch {
                        guard, when_true, ..
                    } => {
                        let condition = self.lookup(guard);
                        self.cursor.begin(id, condition)?;
                        self.depth += 1;
                        self.max_depth = self.max_depth.max(self.depth);
                        self.tasks.push(Task::FinishArm {
                            id,
                            checkpoint: self.definitions.len(),
                            start: self.cursor.pc,
                            first: None,
                            vector: condition.vector(),
                        });
                        self.tasks.push(Task::Require(when_true));
                        return Ok(());
                    }
                };
                self.define(id, result);
            }
            Task::FinishArm {
                id,
                checkpoint,
                start,
                first,
                vector,
            } => {
                let PlanOperation::Branch {
                    when_true,
                    when_false,
                    ..
                } = steps[id.index()].operation
                else {
                    unreachable!("only a branch schedules an arm")
                };
                let input = self.lookup(if first.is_none() {
                    when_true
                } else {
                    when_false
                });
                let slot = self.cursor.arm(id, start, input)?;
                let vector = vector || input.vector();
                // Forget child definitions, but never resurrect old physical
                // contents of recycled slots by rolling back the writer map.
                for local in self.definitions.drain(checkpoint..) {
                    self.visible[local.index()] = None;
                }
                if let Some(first) = first {
                    if first != slot {
                        return Err(Violation::IncompleteMerge);
                    }
                    if slot.vector != vector {
                        return Err(Violation::WrongShape);
                    }
                    let result = self.cursor.join(id, slot)?;
                    self.depth -= 1;
                    self.define(id, result);
                } else {
                    self.cursor.otherwise(id)?;
                    self.tasks.push(Task::FinishArm {
                        id,
                        checkpoint,
                        start: self.cursor.pc,
                        first: Some(slot),
                        vector,
                    });
                    self.tasks.push(Task::Require(when_false));
                }
            }
        }
        Ok(())
    }
}
