use std::collections::BTreeSet;

use millrace_backend::{
    BatchInputs, Column, Destination, EvalError, OutputColumn, PrepareError, Selection,
};
use millrace_bytecode::BytecodeRegisters;
use millrace_core::{ColumnId, RootId};
use millrace_execution_ir::{ExecutionPlan, PlanInput};
use millrace_numerics::Rational;
use millrace_symbols::{BindingSource, NumberDomain, ScalarValue, ValueType};

use crate::register::{Bank, Element, Registers};

pub(super) struct Layout<'plan> {
    pub banks: BytecodeRegisters,
    pub columns: Vec<Input<'plan>>,
    pub outputs: Vec<Output>,
}

pub(super) struct Input<'plan> {
    id: ColumnId,
    plan: &'plan PlanInput,
    pub slot: usize,
}

pub(super) struct Output {
    root: RootId,
    ty: ValueType,
    pub slot: usize,
}

// Append gathered columns and provisional outputs after the physical registers.
// Each uses a distinct slot, independent of register liveness.
fn reserve(banks: &mut BytecodeRegisters, ty: ValueType) -> Result<usize, PrepareError> {
    let bank = match ty {
        ValueType::Boolean => &mut banks.booleans,
        ValueType::Quantity(q) => match q.domain {
            NumberDomain::Integer => &mut banks.integers,
            NumberDomain::Rational => &mut banks.rationals,
        },
    };
    let slot = bank.vectors;
    bank.vectors = slot.checked_add(1).ok_or(PrepareError::ScratchTooLarge)?;
    Ok(slot as usize)
}

impl<'plan> Layout<'plan> {
    pub fn new(
        plan: &'plan ExecutionPlan,
        mut banks: BytecodeRegisters,
    ) -> Result<Self, PrepareError> {
        let mut seen = BTreeSet::new();
        let mut columns = Vec::new();
        for input in plan.inputs() {
            if let BindingSource::Column(id) = input.binding.source
                && seen.insert(id)
            {
                columns.push(Input {
                    id,
                    plan: input,
                    slot: reserve(&mut banks, input.binding.ty)?,
                });
            }
        }
        let mut outputs = Vec::with_capacity(plan.outputs().len());
        for out in plan.outputs() {
            let ty = plan.steps()[out.step.index()].ty;
            outputs.push(Output {
                root: out.root,
                ty,
                slot: reserve(&mut banks, ty)?,
            });
        }
        Ok(Self {
            banks,
            columns,
            outputs,
        })
    }

    pub fn check(
        &self,
        batch: BatchInputs<'_>,
        outputs: &[OutputColumn<'_>],
        capacity: usize,
    ) -> Result<(), EvalError> {
        let lanes = batch.selection.lane_count();
        if lanes > capacity {
            return Err(EvalError::TooManyLanes {
                requested: lanes,
                capacity,
            });
        }
        if batch.columns.len() != self.columns.len() {
            return Err(EvalError::ColumnCount {
                expected: self.columns.len(),
                actual: batch.columns.len(),
            });
        }
        let rows = batch.instances.len();
        for (input, view) in self.columns.iter().zip(batch.columns) {
            let valid = match (input.plan.binding.ty, view.values) {
                (ValueType::Boolean, Column::Boolean(v)) => v.len() == rows,
                (ValueType::Quantity(_), Column::Integer(v)) => v.len() == rows,
                (ValueType::Quantity(q), Column::Rational(v)) => {
                    q.domain == NumberDomain::Rational && v.len() == rows
                }
                _ => false,
            };
            if input.id != view.id || !valid {
                return Err(EvalError::InputLayout { column: input.id });
            }
        }
        if outputs.len() != self.outputs.len() {
            return Err(EvalError::OutputCount {
                expected: self.outputs.len(),
                actual: outputs.len(),
            });
        }
        for (output, view) in self.outputs.iter().zip(outputs) {
            let valid = match (output.ty, &view.values) {
                (ValueType::Boolean, Destination::Boolean(v)) => v.len() >= lanes,
                (ValueType::Quantity(q), Destination::Integer(v)) => {
                    q.domain == NumberDomain::Integer && v.len() >= lanes
                }
                (ValueType::Quantity(q), Destination::Rational(v)) => {
                    q.domain == NumberDomain::Rational && v.len() >= lanes
                }
                _ => false,
            };
            if output.root != view.root || !valid {
                return Err(EvalError::OutputLayout { root: output.root });
            }
        }
        Ok(())
    }

    // A later bad row must not hide an earlier arithmetic fault. Narrow
    // the valid prefix in column order, keeping the first error on ties.
    pub fn gather(
        &self,
        batch: BatchInputs<'_>,
        registers: &mut Registers,
    ) -> (usize, Option<EvalError>) {
        let rows = batch.instances.len();
        let count = batch.selection.lane_count();
        let mut lanes = match batch.selection {
            Selection::Dense { start, .. } => count.min(rows.saturating_sub(start)),
            Selection::Sparse(indices) => indices.iter().position(|&i| i >= rows).unwrap_or(count),
        };
        let mut error = (lanes < count).then_some(EvalError::InvalidRow { lane: lanes });
        for (input, view) in self.columns.iter().zip(batch.columns) {
            if lanes == 0 {
                break;
            }
            let result = match view.values {
                Column::Boolean(v) => input.load(batch, lanes, &mut registers.booleans, |i| {
                    (v[i], ScalarValue::Boolean(v[i]))
                }),
                Column::Integer(v) => {
                    if matches!(input.plan.binding.ty, ValueType::Quantity(q) if q.domain == NumberDomain::Rational)
                    {
                        input.load(batch, lanes, &mut registers.rationals, |i| {
                            (v[i].into(), ScalarValue::Integer(v[i]))
                        })
                    } else {
                        input.load(batch, lanes, &mut registers.integers, |i| {
                            (v[i], ScalarValue::Integer(v[i]))
                        })
                    }
                }
                Column::Rational(v) => input.load(batch, lanes, &mut registers.rationals, |i| {
                    (v[i], as_ratio(v[i]))
                }),
            };
            if let Err((lane, failure)) = result {
                lanes = lane;
                error = Some(failure);
            }
        }
        (lanes, error)
    }

    pub fn publish(&self, regs: &Registers, outputs: &mut [OutputColumn<'_>], lanes: usize) {
        for (output, view) in self.outputs.iter().zip(outputs) {
            let slot = output.slot;
            match &mut view.values {
                Destination::Integer(v) => publish(&regs.integers, slot, &mut v[..lanes]),
                Destination::Rational(v) => publish(&regs.rationals, slot, &mut v[..lanes]),
                Destination::Boolean(v) => publish(&regs.booleans, slot, &mut v[..lanes]),
            }
        }
    }
}

fn as_ratio(value: Rational) -> ScalarValue {
    ScalarValue::Ratio {
        numerator: value.numerator(),
        denominator: value.denominator(),
    }
}

impl Input<'_> {
    fn load<T: Element>(
        &self,
        batch: BatchInputs<'_>,
        lanes: usize,
        bank: &mut Bank<T>,
        read: impl Fn(usize) -> (T, ScalarValue),
    ) -> Result<(), (usize, EvalError)> {
        let mut accept = |lane: usize, row: usize| {
            let (value, scalar) = read(row);
            self.plan.binding.check_value(scalar).map_err(|reason| {
                (
                    lane,
                    EvalError::InvalidInput {
                        instance: batch.instances[row],
                        input: self.plan.id,
                        reason,
                    },
                )
            })?;
            bank.put(self.slot, lane, value);
            Ok(())
        };
        match batch.selection {
            Selection::Dense { start, .. } => {
                for lane in 0..lanes {
                    accept(lane, start + lane)?;
                }
            }
            Selection::Sparse(indices) => {
                for (lane, &row) in indices[..lanes].iter().enumerate() {
                    accept(lane, row)?;
                }
            }
        }
        Ok(())
    }
}

fn publish<T: Element>(bank: &Bank<T>, slot: usize, output: &mut [T]) {
    for (lane, value) in output.iter_mut().enumerate() {
        *value = bank.get(slot, lane);
    }
}
