use millrace_backend::{BatchInputs, EvalError};
use millrace_bytecode::{BytecodeConstants, BytecodeInstruction as Op, BytecodeOperand, BytecodeShape};
use millrace_numerics::{ArithmeticError, Rational};

use crate::Worker;
use crate::batch::Layout;
use crate::mask::Active;
use crate::register::{Fault, Registers};

impl Worker<'_> {
    pub fn execute(&mut self, batch: BatchInputs<'_>, mut lanes: usize) -> Result<(), EvalError> {
        let program = self.program.verified.program();
        let layout = &self.program.layout;
        let pool = program.constants();

        self.masks.reset(lanes);

        let mut active = self.masks.active(lanes);
        let mut failure = None;
        let mut pc = 0;

        while let Some(&op) = program.instructions().get(pc) {
            let failed = match op {
                Op::BeginIf(guard) => {
                    let bank = &self.registers.booleans;
                    let value = bank.resolve(guard, layout, &pool.booleans);

                    self.masks.enter(lanes, |word| bank.guard(value, word));

                    None
                }
                Op::Else => {
                    self.masks.otherwise(lanes);

                    None
                }
                Op::EndIf => {
                    self.masks.leave();

                    None
                }
                Op::RequireInteger(i, ..) | Op::RequireRational(i, ..) | Op::RequireBoolean(i, ..) => {
                    let plan = program.plan();
                    let requirement = &plan.requirements()[i as usize];

                    let millrace_execution_ir::RequirementCondition::Check { op: comparison, .. } =
                        requirement.condition
                    else {
                        unreachable!("verified requirement")
                    };

                    let Err((lane, (left, right))) = self.registers.check(op, comparison, layout, pool, active) else {
                        pc += 1;
                        continue;
                    };

                    let row = batch.selection.row(lane).expect("validated lane");

                    Some((
                        lane,
                        EvalError::Requirement {
                            row,
                            instance: batch.instances[row],
                            root: plan.outputs()[requirement.output].root,
                            reference: requirement.reference,
                            left,
                            op: comparison,
                            right,
                        },
                    ))
                }
                _ => {
                    let result = if let Op::DivideRational(div) = op
                        && div.destination.shape == BytecodeShape::Vector
                        && let Some(Op::FloorRational { destination, value: BytecodeOperand::Register(src) }) =
                            program.instructions().get(pc + 1)
                        && *src == div.destination
                    {
                        // Adjacent verified operations share a mask. Materialize
                        // both results so later demands of the ratio stay valid.
                        let rats = &mut self.registers.rationals;
                        let ints = &mut self.registers.integers;
                        let a = rats.resolve(div.left, layout, &pool.rationals);
                        let b = rats.resolve(div.right, layout, &pool.rationals);

                        active
                            .try_each(|i| {
                                let q = rats.at(a, i).checked_div(rats.at(b, i))?;

                                rats.put(src.index as usize, i, q);
                                ints.put(destination.index as usize, i, q.floor());

                                Ok(())
                            })
                            .map(|()| pc += 1)
                    } else {
                        self.registers.apply(op, layout, pool, active)
                    };

                    // On failure pc still identifies the division. Normal prefix
                    // recovery can repeat the total floor on earlier lanes.
                    match result {
                        Ok(()) => {
                            pc += 1;
                            continue;
                        }
                        Err((lane, reason)) => {
                            let source = program.sources()[pc];
                            let row = batch.selection.row(lane).expect("validated lane");
                            let plan = program.plan();

                            Some((
                                lane,
                                EvalError::Arithmetic {
                                    instance: batch.instances[row],
                                    root: plan.outputs()[source.demand.0 as usize].root,
                                    expression: plan.steps()[source.step.index()].source,
                                    reason,
                                },
                            ))
                        }
                    }
                }
            };

            // Only an earlier lane can outrank this fault. Finish that prefix.
            if let Some((lane, error)) = failed {
                if lane == 0 {
                    return Err(error);
                }

                failure = Some(error);
                lanes = lane;
            }

            active = self.masks.active(lanes);

            pc = if active.first.is_some() {
                pc + 1
            } else {
                self.program.skip[pc]
            };
        }

        match failure {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

impl Registers {
    fn apply(&mut self, op: Op, layout: &Layout, pool: &BytecodeConstants, active: Active<'_>) -> Result<(), Fault> {
        let ints = &mut self.integers;
        let rats = &mut self.rationals;
        let flags = &mut self.booleans;
        let i = &pool.integers;
        let q = &pool.rationals;
        let b = &pool.booleans;

        match op {
            Op::AddInteger(x) => {
                ints.binary(x, layout, i, active, |a, b| a.checked_add(b).ok_or(ArithmeticError::Overflow))?
            }
            Op::SubtractInteger(x) => {
                ints.binary(x, layout, i, active, |a, b| a.checked_sub(b).ok_or(ArithmeticError::Overflow))?
            }
            Op::MultiplyInteger(x) => {
                ints.binary(x, layout, i, active, |a, b| a.checked_mul(b).ok_or(ArithmeticError::Overflow))?
            }
            Op::MaxInteger(x) => ints.binary(x, layout, i, active, |a, b| Ok(a.max(b)))?,
            Op::GreaterInteger(x) => ints.greater(x, layout, i, active, flags),
            Op::AddRational(x) => rats.binary(x, layout, q, active, Rational::checked_add)?,
            Op::SubtractRational(x) => rats.binary(x, layout, q, active, Rational::checked_sub)?,
            Op::MultiplyRational(x) => rats.binary(x, layout, q, active, Rational::checked_mul)?,
            Op::DivideRational(x) => rats.binary(x, layout, q, active, Rational::checked_div)?,
            Op::MaxRational(x) => rats.binary(x, layout, q, active, |a, b| Ok(a.max(b)))?,
            Op::GreaterRational(x) => rats.greater(x, layout, q, active, flags),
            Op::IntegerToRational { destination, value } => {
                rats.convert(destination, ints, ints.resolve(value, layout, i), active, Rational::from)
            }
            Op::FloorRational { destination, value } => {
                ints.convert(destination, rats, rats.resolve(value, layout, q), active, Rational::floor)
            }
            Op::CopyInteger { destination, value } => ints.copy(destination, ints.resolve(value, layout, i), active),
            Op::CopyRational { destination, value } => rats.copy(destination, rats.resolve(value, layout, q), active),
            Op::CopyBoolean { destination, value } => flags.copy(destination, flags.resolve(value, layout, b), active),
            Op::StoreInteger { output, value } => {
                ints.store(layout.outputs[output.0 as usize].slot, ints.resolve(value, layout, i), active)
            }
            Op::StoreRational { output, value } => {
                rats.store(layout.outputs[output.0 as usize].slot, rats.resolve(value, layout, q), active)
            }
            Op::StoreBoolean { output, value } => {
                flags.store(layout.outputs[output.0 as usize].slot, flags.resolve(value, layout, b), active)
            }
            Op::RequireInteger(..)
            | Op::RequireRational(..)
            | Op::RequireBoolean(..)
            | Op::BeginIf(_)
            | Op::Else
            | Op::EndIf => {
                unreachable!("control marker in data instruction")
            }
        }

        Ok(())
    }
}
