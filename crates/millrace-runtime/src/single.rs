//! A single activation over a prepared CPU kernel. All columns are in storage units.
use millrace_backend::{
    Backend, BatchInputs, Column, Destination, EvalError, InputColumn, OutputColumn, PrepareError,
    PreparedProgram, Selection, Target,
};
use millrace_core::{InputId, InstanceId, RootId};
use millrace_execution_ir::ExecutionPlan;
use millrace_numerics::Rational;
use millrace_symbols::{BindingSource, NumberDomain, ScalarValue, ValueType};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Bool(bool),
    Int(i64),
    Ratio(Rational),
}
impl From<Cell> for ScalarValue {
    fn from(v: Cell) -> Self {
        match v {
            Cell::Bool(b) => Self::Boolean(b),
            Cell::Int(n) => Self::Integer(n),
            Cell::Ratio(q) => Self::Ratio {
                numerator: q.numerator(),
                denominator: q.denominator(),
            },
        }
    }
}
impl Cell {
    fn column(&self) -> Column<'_> {
        match self {
            Self::Bool(v) => Column::Boolean(std::slice::from_ref(v)),
            Self::Int(v) => Column::Integer(std::slice::from_ref(v)),
            Self::Ratio(v) => Column::Rational(std::slice::from_ref(v)),
        }
    }
    fn dest(&mut self) -> Destination<'_> {
        match self {
            Self::Bool(v) => Destination::Boolean(std::slice::from_mut(v)),
            Self::Int(v) => Destination::Integer(std::slice::from_mut(v)),
            Self::Ratio(v) => Destination::Rational(std::slice::from_mut(v)),
        }
    }
}
#[derive(Debug)]
pub enum SingleError {
    Missing(InputId),
    Invalid(InputId),
    Prepare(PrepareError),
    Execute(EvalError),
}
pub struct Activation<'a> {
    plan: &'a ExecutionPlan,
    program: Box<dyn PreparedProgram + 'a>,
}
impl<'a> Activation<'a> {
    pub fn prepare(plan: &'a ExecutionPlan, backend: &dyn Backend) -> Result<Self, SingleError> {
        let program = backend
            .prepare(
                plan,
                Target {
                    max_lanes: 1.try_into().unwrap(),
                },
            )
            .map_err(SingleError::Prepare)?;
        Ok(Self { plan, program })
    }
    pub fn evaluate(
        &self,
        args: &BTreeMap<InputId, Cell>,
    ) -> Result<BTreeMap<RootId, Cell>, SingleError> {
        let mut inputs = Vec::with_capacity(self.plan.inputs().len());
        for input in self.plan.inputs() {
            if let BindingSource::Column(id) = input.binding.source {
                let v = args.get(&input.id).ok_or(SingleError::Missing(input.id))?;
                input
                    .binding
                    .check_value((*v).into())
                    .map_err(|_| SingleError::Invalid(input.id))?;
                inputs.push(InputColumn {
                    id,
                    values: v.column(),
                });
            }
        }
        let mut values: Vec<_> = self
            .plan
            .outputs()
            .iter()
            .map(|o| {
                let ty = self.plan.steps()[o.step.index()].ty;
                let value = match ty {
                    ValueType::Boolean => Cell::Bool(false),
                    ValueType::Quantity(q) if q.domain == NumberDomain::Integer => Cell::Int(0),
                    _ => Cell::Ratio(0.into()),
                };
                (o.root, value)
            })
            .collect();
        let mut outputs: Vec<_> = values
            .iter_mut()
            .map(|(root, value)| OutputColumn {
                root: *root,
                values: value.dest(),
            })
            .collect();
        let mut worker = self.program.create_worker();
        worker
            .evaluate(
                BatchInputs {
                    instances: &[InstanceId(0)],
                    columns: &inputs,
                    selection: Selection::Dense { start: 0, count: 1 },
                },
                &mut outputs,
            )
            .map_err(SingleError::Execute)?;
        Ok(values.into_iter().collect())
    }
}
