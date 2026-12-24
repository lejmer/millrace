//! Intersections of unconditional bounds on the same value. Never infer
//! feasibility merely because this conservative check found no conflict.
use millrace_assumption_ir::ConstraintUseIr;
use millrace_core::{ColumnId, ExpressionId};
use millrace_diagnostics::ConstraintError;
use millrace_expression_evaluator::arithmetic::rational;
use millrace_expression_ir::{Comparison, OperandIr};
use millrace_numerics::Rational;
use millrace_symbols::{BindingSource, ScalarValue};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
enum Key {
    Column(ColumnId),
    Expression(ExpressionId),
}

#[derive(Clone, Copy)]
struct End {
    value: Rational,
    strict: bool,
    source: ConstraintUseIr,
}

#[derive(Default)]
struct Range {
    lower: Option<End>,
    upper: Option<End>,
}

#[derive(Default)]
pub(super) struct Bounds(BTreeMap<Key, Range>);

impl Bounds {
    pub fn restrict(
        &mut self,
        operand: OperandIr,
        op: Comparison,
        bound: ScalarValue,
        source: ConstraintUseIr,
        binding: impl Fn(millrace_core::InputId) -> BindingSource,
    ) -> Result<(), ConstraintError> {
        use Comparison::{AtLeast, AtMost, Equal, Greater, Less};
        let key = match operand {
            OperandIr::Expression(id) => Key::Expression(id),
            OperandIr::Input(id) => match binding(id) {
                BindingSource::Column(col) => Key::Column(col),
                BindingSource::Fixed(_) => return Ok(()),
            },
        };
        let value = match bound {
            ScalarValue::Boolean(v) => Rational::from(i64::from(v)),
            n => rational(n).expect("checked bound"),
        };
        let end = End {
            value,
            strict: matches!(op, Less | Greater),
            source,
        };
        let range = self.0.entry(key).or_default();
        if matches!(op, Greater | AtLeast | Equal)
            && range
                .lower
                .is_none_or(|x| (value, end.strict) > (x.value, x.strict))
        {
            range.lower = Some(end);
        }
        if matches!(op, Less | AtMost | Equal)
            && range
                .upper
                .is_none_or(|x| (value, !end.strict) < (x.value, !x.strict))
        {
            range.upper = Some(end);
        }
        if let (Some(a), Some(b)) = (range.lower, range.upper) {
            let empty = if matches!(bound, ScalarValue::Integer(_)) {
                i128::from(a.value.numerator()) + i128::from(a.strict)
                    > i128::from(b.value.numerator()) - i128::from(b.strict)
            } else {
                a.value > b.value || (a.value == b.value && (a.strict || b.strict))
            };
            if empty {
                let prior = if a.source == source {
                    b.source
                } else {
                    a.source
                };
                return Err(ConstraintError::Conflict {
                    operand,
                    other_root: prior.root,
                    other: prior.reference,
                });
            }
        }
        Ok(())
    }
}
