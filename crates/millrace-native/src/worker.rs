use millrace_backend::{Column, Destination};
use millrace_numerics::{ArithmeticError, Rational};
use millrace_symbols::{NumberDomain, ScalarValue, ValueType};

/// Only the boundary uses tagged cells. Generated arithmetic uses native Rust locals.
#[derive(Clone, Copy, Debug)]
pub enum Cell {
    Boolean(bool),
    Integer(i64),
    Rational(Rational),
}

impl Cell {
    pub fn from_fixed(value: ScalarValue, ty: ValueType) -> Self {
        match value {
            ScalarValue::Boolean(v) => Self::Boolean(v),
            ScalarValue::Integer(v) => Self::number(v, ty),
            ScalarValue::Ratio { numerator, denominator } => {
                Self::Rational(Rational::new(numerator, denominator).expect("validated binding"))
            }
        }
    }

    pub fn number(n: i64, ty: ValueType) -> Self {
        match ty {
            ValueType::Quantity(q) if q.domain == NumberDomain::Integer => Self::Integer(n),
            ValueType::Quantity(_) => Self::Rational(n.into()),
            ValueType::Boolean => unreachable!("checked numeric signature"),
        }
    }

    pub fn read(column: Column<'_>, row: usize, ty: ValueType) -> Self {
        match column {
            Column::Boolean(v) => Self::Boolean(v[row]),
            Column::Integer(v) => Self::number(v[row], ty),
            Column::Rational(v) => Self::Rational(v[row]),
        }
    }

    pub fn scalar(self) -> ScalarValue {
        match self {
            Self::Boolean(v) => ScalarValue::Boolean(v),
            Self::Integer(v) => ScalarValue::Integer(v),
            Self::Rational(v) => ScalarValue::Ratio {
                numerator: v.numerator(),
                denominator: v.denominator(),
            },
        }
    }

    pub fn write(self, destination: &mut Destination<'_>, lane: usize) {
        match (self, destination) {
            (Self::Integer(v), Destination::Integer(out)) => out[lane] = v,
            (Self::Boolean(v), Destination::Boolean(out)) => out[lane] = v,
            (Self::Rational(v), Destination::Rational(out)) => out[lane] = v,
            _ => unreachable!("checked output layout"),
        }
    }

    pub fn rational(self) -> Rational {
        match self {
            Self::Integer(v) => v.into(),
            Self::Rational(v) => v,
            Self::Boolean(_) => unreachable!("checked numeric signature"),
        }
    }
}

use super::{Program, Source};
use millrace_backend::{BatchInputs, BatchOutputs, EvalError, KernelWorker, PreparedProgram, ScratchLayout};
use millrace_core::InstanceId;
use millrace_execution_ir::{ExecutionPlan, RequirementCondition};
use millrace_expression_evaluator::arithmetic::compare;

impl PreparedProgram for Program<'_> {
    fn scratch_layout(&self) -> ScratchLayout {
        self.layout
    }

    fn create_worker(&self) -> Box<dyn KernelWorker + '_> {
        Box::new(Worker {
            program: self,
            inputs: self
                .sources
                .iter()
                .map(|s| match *s {
                    Source::Fixed(v) => v,
                    Source::Column(_) => Cell::Integer(0),
                })
                .collect(),
            staged: vec![Cell::Integer(0); self.layout.max_lanes.get() * self.plan.outputs().len()],
        })
    }
}

struct Worker<'a> {
    program: &'a Program<'a>,
    inputs: Vec<Cell>,
    staged: Vec<Cell>,
}

impl KernelWorker for Worker<'_> {
    fn evaluate(&mut self, batch: BatchInputs<'_>, outputs: BatchOutputs<'_, '_>) -> Result<(), EvalError> {
        let p = self.program;

        p.check_layout(batch, &outputs)?;

        let width = p.plan.outputs().len();
        let lanes = batch.selection.lane_count();

        for lane in 0..lanes {
            let row = batch
                .selection
                .row(lane)
                .filter(|&i| i < batch.instances.len())
                .ok_or(EvalError::InvalidRow { lane })?;

            let instance = batch.instances[row];

            for (i, s) in p.sources.iter().enumerate() {
                if let Source::Column(slot) = *s {
                    let input = p.plan.inputs()[i];
                    let v = Cell::read(batch.columns[slot].values, row, input.binding.ty);

                    input
                        .binding
                        .check_value(v.scalar())
                        .map_err(|reason| EvalError::InvalidInput { instance, input: input.id, reason })?;

                    self.inputs[i] = v;
                }
            }

            (p.kernel)(&mut Frame {
                plan: p.plan,
                row,
                instance,
                inputs: &self.inputs,
                outputs: &mut self.staged[lane * width..(lane + 1) * width],
            })?;
        }

        for (lane, values) in self.staged.chunks_exact(width).take(lanes).enumerate() {
            for (v, column) in values.iter().zip(&mut *outputs) {
                v.write(&mut column.values, lane)
            }
        }

        Ok(())
    }
}

/// Generated code gets one private provisional row, never the simulation.
pub struct Frame<'a> {
    plan: &'a ExecutionPlan,
    row: usize,
    instance: InstanceId,
    inputs: &'a [Cell],
    outputs: &'a mut [Cell],
}

impl Frame<'_> {
    #[inline]
    pub fn boolean(&self, i: usize) -> bool {
        let Cell::Boolean(v) = self.inputs[i] else {
            unreachable!()
        };

        v
    }

    #[inline]
    pub fn integer(&self, i: usize) -> i64 {
        let Cell::Integer(v) = self.inputs[i] else {
            unreachable!()
        };

        v
    }

    #[inline]
    pub fn rational(&self, i: usize) -> Rational {
        self.inputs[i].rational()
    }

    #[inline]
    pub fn store(&mut self, i: usize, v: Cell) {
        self.outputs[i] = v
    }

    #[cold]
    pub fn fault(&self, i: usize, root: usize, reason: ArithmeticError) -> EvalError {
        EvalError::Arithmetic {
            instance: self.instance,
            root: self.plan.outputs()[root].root,
            expression: self.plan.steps()[i].source,
            reason,
        }
    }

    pub fn require(&self, i: usize, a: Cell, b: Cell) -> Result<(), EvalError> {
        let r = self.plan.requirements()[i];

        let RequirementCondition::Check { op, .. } = r.condition else {
            unreachable!()
        };

        let left = a.scalar();
        let right = b.scalar();

        if compare(op, left, right) {
            return Ok(());
        }

        Err(EvalError::Requirement {
            row: self.row,
            instance: self.instance,
            root: self.plan.outputs()[r.output].root,
            reference: r.reference,
            left,
            op,
            right,
        })
    }
}
