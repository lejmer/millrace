//! Local derivatives on the continuous extension of checked scalar IR.
//! Evaluate each selected definition once. Inactive branches can carry errors.
use millrace_core::{ColumnId, ExpressionId, InputId, RootId};
use millrace_expression_ir::{BinaryOperator as Op, ExpressionIr as Expr, OperandIr as Arg};
use millrace_numerics::{ArithmeticError, Rational as Q};
use millrace_symbols::{BindingSource, NumberDomain, ScalarValue, Unit, ValueType};
use millrace_type_checker::ValidatedModelSelection;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open {
    Missing,
    Domain,
    Discrete,
    Budget,
    Boundary(ExpressionId),
    Unsupported(ExpressionId),
    Arithmetic(ArithmeticError),
}

impl From<ArithmeticError> for Open {
    fn from(e: ArithmeticError) -> Self {
        Self::Arithmetic(e)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Jet {
    pub value: Q,
    pub left: Q,
    pub right: Q,
}

impl Jet {
    fn constant(value: Q) -> Self {
        Self { value, left: 0.into(), right: 0.into() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    Constant,
    Sum,
    Difference,
    Product,
    Twice(Arg),
    Quotient,
    Maximum,
    LocallyConstant,
    Branch(bool),
}

#[derive(Debug)]
pub struct Derivation {
    pub root: RootId,
    pub variable: InputId,
    pub units: (Unit, Unit),
    pub result: Jet,
    pub steps: Vec<(ExpressionId, Rule)>,
}

fn binary(id: ExpressionId, op: Op, a: Jet, b: Jet, same: Option<Arg>) -> Result<(Jet, Rule), Open> {
    let x = a.value;
    let y = b.value;
    let zero = Q::from(0);

    let slope = |dx: Q, dy: Q| -> Result<Q, Open> {
        Ok(match op {
            Op::Add => dx.checked_add(dy)?,
            Op::Subtract => dx.checked_sub(dy)?,
            Op::Multiply => dx.checked_mul(y)?.checked_add(x.checked_mul(dy)?)?,
            Op::Divide => dx.checked_sub(x.checked_div(y)?.checked_mul(dy)?)?.checked_div(y)?,
            _ => return Err(Open::Unsupported(id)),
        })
    };

    let (value, rule) = match op {
        Op::Add => (x.checked_add(y)?, Rule::Sum),
        Op::Subtract => (x.checked_sub(y)?, Rule::Difference),
        Op::Multiply => (x.checked_mul(y)?, same.map_or(Rule::Product, Rule::Twice)),
        Op::Divide => (x.checked_div(y)?, Rule::Quotient),
        Op::Max => {
            let z = if x == y {
                Jet {
                    value: x,
                    left: a.left.min(b.left),
                    right: a.right.max(b.right),
                }
            } else if x > y {
                a
            } else {
                b
            };

            return Ok((z, Rule::Maximum));
        }
        Op::Greater => {
            if x == y {
                return Err(Open::Boundary(id));
            }

            return Ok((
                Jet::constant(if x > y {
                    1.into()
                } else {
                    zero
                }),
                Rule::LocallyConstant,
            ));
        }
    };

    Ok((
        Jet {
            value,
            left: slope(a.left, b.left)?,
            right: slope(a.right, b.right)?,
        },
        rule,
    ))
}

/// Vary the column bound to the named input. Multiple ports backed by
/// the same column necessarily move together in a model evaluation.
pub fn differentiate(
    selection: &ValidatedModelSelection<'_>,
    root: RootId,
    variable: InputId,
    columns: &BTreeMap<ColumnId, ScalarValue>,
    budget: usize,
) -> Result<Derivation, Open> {
    let graph = selection.dependencies();
    let result = graph.roots().iter().find(|r| r.0 == root).ok_or(Open::Missing)?.1;
    let slot = graph.input_index(variable).ok_or(Open::Missing)?;
    let v = selection.resolved_inputs()[slot].binding;

    let (ValueType::Quantity(input), ValueType::Quantity(output)) =
        (v.ty, selection.expression_type(result).ok_or(Open::Missing)?)
    else {
        return Err(Open::Domain);
    };

    if input.domain != NumberDomain::Rational || !matches!(v.source, BindingSource::Column(_)) {
        return Err(Open::Discrete);
    }

    let end = graph.expression_index(result).ok_or(Open::Missing)?;

    if end >= budget {
        return Err(Open::Budget);
    }

    let mut values: Vec<Result<(Jet, Rule), Open>> = Vec::with_capacity(end + 1);

    for node in &graph.definitions()[..=end] {
        let id = node.id;

        let get = |arg: Arg| -> Result<Jet, Open> {
            match arg {
                Arg::Expression(k) => Ok(values[graph.expression_index(k).ok_or(Open::Missing)?]?.0),
                Arg::Input(k) => {
                    let b = selection.resolved_inputs()[graph.input_index(k).ok_or(Open::Missing)?].binding;

                    let raw = match b.source {
                        BindingSource::Column(c) => *columns.get(&c).ok_or(Open::Missing)?,
                        BindingSource::Fixed(s) => s,
                    };

                    b.check_value(raw).map_err(|_| Open::Domain)?;

                    let value = match raw {
                        ScalarValue::Integer(i) => Q::from(i),
                        ScalarValue::Ratio { numerator, denominator } => Q::new(numerator, denominator)?,
                        ScalarValue::Boolean(v) => Q::from(i64::from(v)),
                    };

                    let d = Q::from(i64::from(b.source == v.source));

                    Ok(Jet { value, left: d, right: d })
                }
            }
        };

        let eval = || {
            Ok(match *node.expression {
                Expr::Zero(_) => (Jet::constant(0.into()), Rule::Constant),
                Expr::One => (Jet::constant(1.into()), Rule::Constant),
                Expr::Binary { op, left, right } => {
                    binary(id, op, get(left)?, get(right)?, (left == right).then_some(left))?
                }
                Expr::Floor(x) => {
                    let value = get(x)?.value;

                    if value.denominator() == 1 {
                        return Err(Open::Boundary(id));
                    }

                    (Jet::constant(value.floor().into()), Rule::LocallyConstant)
                }
                Expr::If { guard, when_true, when_false } => {
                    let yes = get(guard)?.value != 0.into();

                    (
                        get(if yes {
                            when_true
                        } else {
                            when_false
                        })?,
                        Rule::Branch(yes),
                    )
                }
                Expr::Custom { .. } => return Err(Open::Unsupported(id)),
            })
        };

        values.push(eval());
    }

    let mut active = vec![false; end + 1];

    active[end] = true;

    let mut steps = Vec::new();

    for i in (0..=end).rev() {
        if !active[i] {
            continue;
        }

        let node = graph.definitions()[i];
        let rule = values[i]?.1;

        steps.push((node.id, rule));

        for (k, arg) in node.expression.operands().enumerate() {
            if matches!((rule, k), (Rule::Branch(true), 2) | (Rule::Branch(false), 1)) {
                continue;
            }

            if let Arg::Expression(id) = arg {
                active[graph.expression_index(id).unwrap()] = true;
            }
        }
    }

    steps.reverse();

    Ok(Derivation {
        root,
        variable,
        units: (output.unit, input.unit),
        result: values[end]?.0,
        steps,
    })
}

/// I[U < p] for U uniform on (0,1). A path at equality has no derivative.
pub fn uniform_indicator(p: Q, u: Q) -> Result<(Option<Q>, Q), Open> {
    let interior = |x: Q| x > 0.into() && x < 1.into();

    if !interior(p) || !interior(u) {
        return Err(Open::Domain);
    }

    Ok(((p != u).then(|| 0.into()), 1.into()))
}

pub fn finite_change(before: Q, after: Q) -> Result<Q, Open> {
    Ok(after.checked_sub(before)?)
}
