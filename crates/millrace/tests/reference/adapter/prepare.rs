use std::collections::{BTreeMap, BTreeSet};

use millrace::{
    BindingSource, ExecutionPlan, InputAccess, NumberDomain, PlanOperand, PlanOperation,
    PlanStepId, QuantityType, Unit, ValueType,
};
use millrace_backend::{
    Backend, BatchInputs, BatchOutputs, Column, Destination, EvalError, PrepareError,
    PreparedProgram, ScratchLayout, Target,
};
use millrace_type_checker::binary_result_type;

use super::{ScalarBackend, ScalarProgram, Source, Value};

impl Backend for ScalarBackend {
    fn prepare<'p>(
        &self,
        plan: &'p ExecutionPlan,
        target: Target,
    ) -> Result<Box<dyn PreparedProgram + 'p>, PrepareError> {
        let mut slots = BTreeMap::new();
        let mut columns = Vec::new();
        let mut sources = Vec::with_capacity(plan.inputs().len());
        for input in plan.inputs() {
            let binding = input.binding;
            if binding.access != InputAccess::Readable || binding.validate().is_err() {
                return Err(PrepareError::InvalidInput(input.id));
            }
            sources.push(match binding.source {
                BindingSource::Fixed(value) => Source::Fixed(Value::from_fixed(value, binding.ty)),
                BindingSource::Column(id) => {
                    let slot = *slots.entry(id).or_insert_with(|| {
                        columns.push((id, binding.ty));
                        columns.len() - 1
                    });
                    if columns[slot].1 != binding.ty {
                        return Err(PrepareError::InvalidInput(input.id));
                    }
                    Source::Column(slot)
                }
            });
        }
        check_steps(plan)?;
        let mut roots = BTreeSet::new();
        for out in plan.outputs() {
            if !roots.insert(out.root) {
                return Err(PrepareError::DuplicateRoot(out.root));
            }
        }
        let lanes = target.max_lanes.get();
        let count = lanes
            .checked_mul(plan.outputs().len())
            .ok_or(PrepareError::ScratchTooLarge)?;
        let bytes = count
            .checked_mul(size_of::<Value>())
            .and_then(|n| {
                n.checked_add(
                    plan.steps()
                        .len()
                        .checked_mul(size_of::<Option<Value>>() + size_of::<PlanStepId>())?,
                )
            })
            .and_then(|n| n.checked_add(plan.inputs().len().checked_mul(size_of::<Value>())?))
            .filter(|&n| n <= isize::MAX as usize)
            .ok_or(PrepareError::ScratchTooLarge)?;
        Ok(Box::new(ScalarProgram {
            plan,
            columns,
            sources,
            layout: ScratchLayout {
                max_lanes: target.max_lanes,
                bytes,
            },
        }))
    }
}

// Public from_parts checks topology only. Reject incompatible operations
// even in a branch which happens to be inactive in the first batch.
fn check_steps(plan: &ExecutionPlan) -> Result<(), PrepareError> {
    let ty = |operand| match operand {
        PlanOperand::Input(slot) => plan.inputs()[slot.index()].binding.ty,
        PlanOperand::Result(step) => plan.steps()[step.index()].ty,
    };
    for step in plan.steps() {
        let inferred = match step.operation {
            PlanOperation::One => Some(QuantityType::rational(Unit::Scalar).into()),
            PlanOperation::Zero(q) => {
                (!matches!(q.unit, Unit::Price(..) | Unit::SharesPerLot(_))).then_some(q.into())
            }
            PlanOperation::Binary { op, left, right } => {
                binary_result_type(op, ty(left), ty(right))
            }
            PlanOperation::Floor(input) => match ty(input) {
                ValueType::Quantity(q) => Some(QuantityType::integer(q.unit).into()),
                ValueType::Boolean => None,
            },
            PlanOperation::Branch {
                guard,
                when_true,
                when_false,
            } => (ty(guard) == ValueType::Boolean && ty(when_true) == ty(when_false))
                .then_some(ty(when_true)),
        };
        if inferred != Some(step.ty) {
            return Err(PrepareError::UnsupportedStep(step.source));
        }
    }
    Ok(())
}

impl ScalarProgram<'_> {
    pub(super) fn check_layout(
        &self,
        batch: BatchInputs<'_>,
        outputs: &BatchOutputs<'_, '_>,
    ) -> Result<(), EvalError> {
        let lanes = batch.selection.lane_count();
        if lanes > self.layout.max_lanes.get() {
            return Err(EvalError::TooManyLanes {
                requested: lanes,
                capacity: self.layout.max_lanes.get(),
            });
        }
        if batch.columns.len() != self.columns.len() {
            return Err(EvalError::ColumnCount {
                expected: self.columns.len(),
                actual: batch.columns.len(),
            });
        }
        for (&(id, ty), view) in self.columns.iter().zip(batch.columns) {
            if id != view.id || !compatible(ty, view.values, batch.instances.len()) {
                return Err(EvalError::InputLayout { column: id });
            }
        }
        let expected = self.plan.outputs();
        if outputs.len() != expected.len() {
            return Err(EvalError::OutputCount {
                expected: expected.len(),
                actual: outputs.len(),
            });
        }
        for (out, view) in expected.iter().zip(outputs.iter()) {
            let ty = self.plan.steps()[out.step.index()].ty;
            let valid = match (&view.values, ty) {
                (Destination::Boolean(v), ValueType::Boolean) => v.len() >= lanes,
                (Destination::Integer(v), ValueType::Quantity(q)) => {
                    q.domain == NumberDomain::Integer && v.len() >= lanes
                }
                (Destination::Rational(v), ValueType::Quantity(q)) => {
                    q.domain == NumberDomain::Rational && v.len() >= lanes
                }
                _ => false,
            };
            if out.root != view.root || !valid {
                return Err(EvalError::OutputLayout { root: out.root });
            }
        }
        Ok(())
    }
}

fn compatible(ty: ValueType, column: Column<'_>, rows: usize) -> bool {
    match (column, ty) {
        (Column::Boolean(v), ValueType::Boolean) => v.len() == rows,
        (Column::Integer(v), ValueType::Quantity(_)) => v.len() == rows,
        (Column::Rational(v), ValueType::Quantity(q)) => {
            q.domain == NumberDomain::Rational && v.len() == rows
        }
        _ => false,
    }
}
