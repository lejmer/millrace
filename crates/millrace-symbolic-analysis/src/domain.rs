//! Conservative totality check on an interval, one finite integer axis
//! and both states of a Boolean. No inference from sampled evaluations.
use crate::ThresholdDerivation;
use millrace_core::{ColumnId, ExpressionId, InlineIndex, InputId};
use millrace_expression_ir::{BinaryOperator, ExpressionIr, OperandIr};
use millrace_numerics::Rational;
use millrace_symbols::{BindingSource, NumberDomain, ScalarValue, ValueType};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ThresholdDomain<'a> {
    pub variable: InputId,
    pub guard: InputId,
    pub lower: Rational,
    pub upper: Rational,
    /// Positive integers in strictly increasing order.
    pub parameters: &'a [i64],
    /// Machine guarantee for reduced rational inputs. The mathematical
    /// partition still covers the full closed interval.
    pub max_denominator: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DomainError {
    Empty,
    InvalidAxes,
    InvalidParameter(i64),
    MissingColumn(ColumnId),
    InvalidInput(InputId),
    UnboundedInput,
    PossibleOverflow(ExpressionId),
    PossibleZeroDivisor(ExpressionId),
}

// Absolute bounds on numerator and positive denominator. Omitting
// cancellation can only make the certificate harder to establish.
#[derive(Clone, Copy)]
struct Size {
    n: u64,
    d: u64,
    nonzero: bool,
}

impl Size {
    fn exact(v: ScalarValue) -> Self {
        let (n, d) = match v {
            ScalarValue::Integer(n) => (n, 1),
            ScalarValue::Ratio {
                numerator,
                denominator,
            } => (numerator, denominator),
            ScalarValue::Boolean(v) => (i64::from(v), 1),
        };
        Self {
            n: n.unsigned_abs(),
            d: d as u64,
            nonzero: n != 0,
        }
    }

    fn union(self, b: Self) -> Self {
        Self {
            n: self.n.max(b.n),
            d: self.d.max(b.d),
            nonzero: self.nonzero && b.nonzero,
        }
    }

    fn binary(self, op: BinaryOperator, b: Self, id: ExpressionId) -> Result<Self, DomainError> {
        use BinaryOperator::*;
        let product = |x: u64, y: u64| x.saturating_mul(y);
        let nonzero = self.nonzero && b.nonzero;
        Ok(match op {
            Add | Subtract => Self {
                n: product(self.n, b.d).saturating_add(product(self.d, b.n)),
                d: product(self.d, b.d),
                nonzero: false,
            },
            Multiply => Self {
                n: product(self.n, b.n),
                d: product(self.d, b.d),
                nonzero,
            },
            Divide => {
                if !b.nonzero {
                    return Err(DomainError::PossibleZeroDivisor(id));
                }
                Self {
                    n: product(self.n, b.d),
                    d: product(self.d, b.n),
                    nonzero,
                }
            }
            Max => self.union(b),
            Greater => Self {
                n: 1,
                d: 1,
                nonzero: false,
            },
        })
    }
}

/// Certify the selected arithmetic, independently of candidate restrictions.
/// Check both arms conservatively. A refusal is an open obligation.
pub fn check_definedness(
    proof: &ThresholdDerivation<'_, '_>,
    domain: ThresholdDomain<'_>,
) -> Result<(), DomainError> {
    use DomainError::*;
    let Some(&max) = domain.parameters.last() else {
        return Err(Empty);
    };
    if domain.lower > domain.upper {
        return Err(Empty);
    }
    let mut previous = 0;
    for &p in domain.parameters {
        if p <= previous {
            return Err(InvalidParameter(p));
        }
        previous = p;
    }
    let selection = proof.selection();
    let graph = selection.dependencies();
    let inputs = selection.resolved_inputs();
    let mut background = InlineIndex::default();
    for &(column, value) in proof.background() {
        background.insert(column, value);
    }
    let axis = |id, ty: Option<NumberDomain>| {
        let input = inputs[graph.input_index(id).ok_or(InvalidAxes)?].binding;
        let BindingSource::Column(col) = input.source else {
            return Err(InvalidAxes);
        };
        let actual = match input.ty {
            ValueType::Quantity(q) => Some(q.domain),
            ValueType::Boolean => None,
        };
        if ty != actual || background.get(col).is_some() {
            return Err(InvalidAxes);
        }
        Ok(col)
    };
    let x = axis(domain.variable, Some(NumberDomain::Rational))?;
    let flag = axis(domain.guard, None)?;
    let param = axis(
        proof.query().parameter.ok_or(InvalidAxes)?,
        Some(NumberDomain::Integer),
    )?;
    let den = domain.max_denominator;
    if den < domain.lower.denominator().max(domain.upper.denominator()) {
        return Err(UnboundedInput);
    }
    let mut n = 0;
    for q in [domain.lower, domain.upper] {
        let magnitude =
            u128::from(q.numerator().unsigned_abs()) * den as u128 / q.denominator() as u128;
        if magnitude > i64::MAX as u128 {
            return Err(UnboundedInput);
        }
        n = n.max(magnitude as u64);
    }
    let mut sizes = Vec::with_capacity(inputs.len() + graph.definitions().len());
    for input in inputs {
        let binding = input.binding;
        let size = match binding.source {
            BindingSource::Fixed(v) => Size::exact(v),
            BindingSource::Column(c) if c == x => {
                for q in [domain.lower, domain.upper] {
                    binding
                        .check_value(ScalarValue::Ratio {
                            numerator: q.numerator(),
                            denominator: q.denominator(),
                        })
                        .map_err(|_| InvalidInput(input.id))?;
                }
                Size {
                    n,
                    d: den as u64,
                    nonzero: domain.lower > 0.into() || domain.upper < 0.into(),
                }
            }
            BindingSource::Column(c) if c == param => Size::exact(ScalarValue::Integer(max)),
            BindingSource::Column(c) if c == flag => Size {
                n: 1,
                d: 1,
                nonzero: false,
            },
            BindingSource::Column(c) => {
                let v = background.get(c).ok_or(MissingColumn(c))?;
                Size::exact(v)
            }
        };
        sizes.push(size);
    }
    for node in graph.definitions() {
        let get = |v| {
            sizes[match v {
                OperandIr::Input(id) => graph.input_index(id).unwrap(),
                OperandIr::Expression(id) => inputs.len() + graph.expression_index(id).unwrap(),
            }]
        };
        let result = match *node.expression {
            ExpressionIr::Zero(_) => Size::exact(ScalarValue::Integer(0)),
            ExpressionIr::One => Size::exact(ScalarValue::Integer(1)),
            ExpressionIr::Floor(v) => Size {
                n: get(v).n,
                d: 1,
                nonzero: false,
            },
            ExpressionIr::Binary { op, left, right } => {
                get(left).binary(op, get(right), node.id)?
            }
            ExpressionIr::If {
                when_true,
                when_false,
                ..
            } => get(when_true).union(get(when_false)),
            ExpressionIr::Custom { .. } => unreachable!("checked expression"),
        };
        if result.n.max(result.d) > i64::MAX as u64 {
            return Err(PossibleOverflow(node.id));
        }
        sizes.push(result);
    }
    Ok(())
}
