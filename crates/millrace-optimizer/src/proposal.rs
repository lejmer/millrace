use millrace_core::{InputId, RootId};
use millrace_execution_ir::ExecutionPlan;
use millrace_numerics::Rational;
use millrace_symbols::{BindingSource, ScalarValue};
use std::collections::BTreeMap;

pub struct Observation<'a> {
    pub bindings: &'a BTreeMap<InputId, ScalarValue>,
    pub value: Rational,
}
/// A conjecture pinned to one plan and pair of observations. This object
/// grants no permission to replace any operation.
pub struct AffineProposal<'a> {
    pub plan: &'a ExecutionPlan,
    pub root: RootId,
    pub variable: InputId,
    pub offset: Rational,
    pub coefficient: Rational,
    pub observations: [Observation<'a>; 2],
}
fn numeric(v: ScalarValue) -> Option<Rational> {
    match v {
        ScalarValue::Integer(i) => Some(i.into()),
        ScalarValue::Ratio {
            numerator,
            denominator,
        } => Rational::new(numerator, denominator).ok(),
        ScalarValue::Boolean(_) => None,
    }
}
pub fn propose_affine<'a>(
    plan: &'a ExecutionPlan,
    root: RootId,
    variable: InputId,
    observations: [Observation<'a>; 2],
) -> Option<AffineProposal<'a>> {
    if !plan.outputs().iter().any(|o| o.root == root) {
        return None;
    }
    let [a, b] = &observations;
    let mut x = None;
    for input in plan.inputs() {
        if !matches!(input.binding.source, BindingSource::Column(_)) {
            continue;
        }
        let lhs = *a.bindings.get(&input.id)?;
        let rhs = *b.bindings.get(&input.id)?;
        input.binding.check_value(lhs).ok()?;
        input.binding.check_value(rhs).ok()?;
        if input.id == variable {
            x = Some((numeric(lhs)?, numeric(rhs)?))
        } else if lhs != rhs {
            return None;
        }
    }
    let (x, y) = x?;
    let coefficient = b
        .value
        .checked_sub(a.value)
        .ok()?
        .checked_div(y.checked_sub(x).ok()?)
        .ok()?;
    let offset = a.value.checked_sub(coefficient.checked_mul(x).ok()?).ok()?;
    Some(AffineProposal {
        plan,
        root,
        variable,
        offset,
        coefficient,
        observations,
    })
}
