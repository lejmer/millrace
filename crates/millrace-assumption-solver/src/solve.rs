use millrace_assumption_ir::{ConstraintRole, PredicateIr};
use millrace_assumption_resolver::{ResolvedConstraint, ResolvedInput};
use millrace_core::ExpressionId;
use millrace_dependency_analysis::{ConstraintDependencies, ExpressionDependencyGraph};
use millrace_diagnostics::{CompileError, ConstraintError};
use millrace_expression_evaluator::arithmetic::{binary, compare, normalise, rational};
use millrace_expression_ir::{BinaryOperator, Comparison, ExpressionIr, OperandIr};
use millrace_numerics::ArithmeticError;
use millrace_symbols::{BindingSource, ScalarValue, Unit, ValueType};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequirementResolution {
    Inactive,
    Proven,
    Deferred,
}

#[derive(Clone, Copy, Debug)]
pub struct ResolvedRequirement<'a> {
    pub output: usize,
    pub constraint: ResolvedConstraint<'a>,
    pub resolution: RequirementResolution,
}

// A total value can be demanded without introducing a failure on valid inputs.
// A trapping expression must still run, even for an apparently tautological test.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Fact {
    Exact(ScalarValue),
    Total,
    Unknown,
    Fault(ExpressionId, ArithmeticError),
}

impl Fact {
    fn total(self) -> bool {
        matches!(self, Self::Total | Self::Exact(_))
    }

    fn checked(self) -> Result<Self, ConstraintError> {
        if let Self::Fault(expression, reason) = self {
            return Err(ConstraintError::Undefined { expression, reason });
        }
        Ok(self)
    }
}

fn fold(id: ExpressionId, expr: ExpressionIr, get: impl Fn(OperandIr) -> Fact) -> Fact {
    let exact = |result: Result<ScalarValue, ArithmeticError>| match result {
        Ok(value) => Fact::Exact(value),
        Err(error) => Fact::Fault(id, error),
    };
    match expr {
        ExpressionIr::Zero(q) => exact(normalise(ScalarValue::Integer(0), q.into())),
        ExpressionIr::One => Fact::Exact(ScalarValue::Ratio {
            numerator: 1,
            denominator: 1,
        }),
        ExpressionIr::Floor(value) => match get(value) {
            Fact::Exact(x) => exact(rational(x).map(|v| ScalarValue::Integer(v.floor()))),
            other => other,
        },
        ExpressionIr::Binary { op, left, right } => match (get(left), get(right)) {
            (fault @ Fact::Fault(..), _) | (_, fault @ Fact::Fault(..)) => fault,
            (a, _) if left == right && a.total() && op == BinaryOperator::Greater => {
                Fact::Exact(ScalarValue::Boolean(false))
            }
            (Fact::Exact(a), Fact::Exact(b)) => exact(binary(op, a, b)),
            (Fact::Total, Fact::Exact(b))
                if op == BinaryOperator::Divide && rational(b) == Ok(0.into()) =>
            {
                Fact::Fault(id, ArithmeticError::DivisionByZero)
            }
            (a, b)
                if a.total()
                    && b.total()
                    && matches!(op, BinaryOperator::Max | BinaryOperator::Greater) =>
            {
                Fact::Total
            }
            _ => Fact::Unknown,
        },
        ExpressionIr::If {
            guard,
            when_true,
            when_false,
        } => match get(guard) {
            Fact::Exact(ScalarValue::Boolean(v)) => get(if v { when_true } else { when_false }),
            fault @ Fact::Fault(..) => fault,
            Fact::Total => {
                let (a, b) = (get(when_true), get(when_false));
                if a == b {
                    a
                } else if a.total() && b.total() {
                    Fact::Total
                } else {
                    Fact::Unknown
                }
            }
            _ => Fact::Unknown,
        },
        ExpressionIr::Custom { .. } => unreachable!("checked expression"),
    }
}

/// Check independently of any proposed conclusion or other requirement.
/// Faults are facts until demanded by a known applicable use.
pub fn solve_requirements<'a>(
    dependencies: &ConstraintDependencies<'a>,
    inputs: &[ResolvedInput],
) -> Result<Vec<ResolvedRequirement<'a>>, CompileError> {
    solve_selected(
        dependencies.graph(),
        inputs,
        dependencies.constraints(),
        &[],
    )
}
/// Resolve typed requirements whose uses follow root order. Also check
/// demanded outputs for independently established arithmetic failures.
pub fn solve_selected<'a>(
    graph: &ExpressionDependencyGraph<'_>,
    inputs: &[ResolvedInput],
    constraints: &[ResolvedConstraint<'a>],
    outputs: &[millrace_core::RootId],
) -> Result<Vec<ResolvedRequirement<'a>>, CompileError> {
    let binding = |id| inputs[graph.input_index(id).expect("checked input")].binding;
    let fact = |facts: &[Fact], operand| match operand {
        OperandIr::Expression(id) => facts[graph.expression_index(id).expect("checked expression")],
        OperandIr::Input(id) => {
            let b = binding(id);
            match b.source {
                BindingSource::Column(_) => Fact::Total,
                BindingSource::Fixed(value) => {
                    Fact::Exact(normalise(value, b.ty).expect("checked input"))
                }
            }
        }
    };
    let mut facts = Vec::with_capacity(graph.definitions().len());
    for node in graph.definitions() {
        let value = fold(node.id, *node.expression, |operand| fact(&facts, operand));
        facts.push(value);
    }
    let get = |operand| fact(&facts, operand);
    let mut bounds = crate::bounds::Bounds::default();
    let mut output = 0;
    let mut decisions = Vec::with_capacity(constraints.len());
    for &constraint in constraints {
        let usage = constraint.usage;
        if usage.role == ConstraintRole::Candidate {
            continue;
        }
        while let Some(&(id, _)) = graph.roots().get(output) {
            if id == usage.root {
                break;
            }
            output += 1;
        }
        if output == graph.roots().len() {
            return Err(CompileError::UnknownRoot(usage.root));
        }
        let mut decide = || {
            use RequirementResolution::{Deferred, Inactive, Proven};
            let guard = constraint
                .declaration
                .guard
                .map(get)
                .unwrap_or(Fact::Exact(ScalarValue::Boolean(true)))
                .checked()?;
            if guard == Fact::Exact(ScalarValue::Boolean(false)) {
                return Ok(Inactive);
            }
            let active = guard == Fact::Exact(ScalarValue::Boolean(true));
            let (left, op, right) = match constraint.declaration.predicate {
                PredicateIr::Holds(value) => (
                    get(value),
                    Comparison::Equal,
                    Fact::Exact(ScalarValue::Boolean(true)),
                ),
                PredicateIr::Compare { left, op, right } => {
                    let a = get(left);
                    let b = get(right);
                    if guard.total() && a.total() && b.total() {
                        let outcome = if left == right {
                            Some(op.holds(0, 0))
                        } else {
                            match (left, a, right, b) {
                                (OperandIr::Input(id), Fact::Total, _, Fact::Exact(bound)) => {
                                    domain_test(binding(id).ty, op, bound)
                                }
                                (_, Fact::Exact(bound), OperandIr::Input(id), Fact::Total) => {
                                    domain_test(binding(id).ty, op.reverse(), bound)
                                }
                                _ => None,
                            }
                        };
                        match outcome {
                            Some(true) => return Ok(Proven),
                            Some(false) if active => {
                                return Err(ConstraintError::ImpossibleComparison);
                            }
                            _ => {}
                        }
                    }
                    (a, op, b)
                }
            };
            if active {
                left.checked()?;
                right.checked()?;
            }
            if let (Fact::Exact(left), Fact::Exact(right)) = (left, right) {
                if compare(op, left, right) {
                    if guard.total() {
                        return Ok(Proven);
                    }
                } else if active {
                    return Err(ConstraintError::Violation { left, op, right });
                }
            }
            if active {
                let predicate = constraint.declaration.predicate;
                let bound = match (predicate, left, right) {
                    (PredicateIr::Holds(x), _, Fact::Exact(b))
                    | (PredicateIr::Compare { left: x, .. }, _, Fact::Exact(b)) => Some((x, op, b)),
                    (PredicateIr::Compare { right: x, .. }, Fact::Exact(a), _) => {
                        Some((x, op.reverse(), a))
                    }
                    _ => None,
                };
                if let Some((x, op, b)) = bound {
                    bounds.restrict(x, op, b, usage, |id| binding(id).source)?;
                } else if let PredicateIr::Compare { left, right, .. } = predicate {
                    bounds.relate(left, op, right, usage, |id| binding(id).source)?;
                }
            }
            if usage.role == ConstraintRole::RequiredStatic {
                return Err(ConstraintError::UnprovenRequirement);
            }
            Ok(Deferred)
        };
        let resolution = decide().map_err(|reason| CompileError::Constraint {
            root: usage.root,
            reference: usage.reference,
            reason,
        })?;
        decisions.push(ResolvedRequirement {
            output,
            constraint,
            resolution,
        });
    }
    for &root in outputs {
        let &id = graph
            .model_ir()
            .roots
            .get(&root)
            .ok_or(CompileError::UnknownRoot(root))?;
        let index = graph
            .expression_index(id)
            .ok_or(CompileError::UnknownRoot(root))?;
        if let Fact::Fault(expression, reason) = facts[index] {
            return Err(CompileError::UndefinedOutput {
                root,
                expression,
                reason,
            });
        }
    }
    Ok(decisions)
}

// Decide only comparisons independent of the particular admitted row.
fn domain_test(ty: ValueType, op: Comparison, bound: ScalarValue) -> Option<bool> {
    let ValueType::Quantity(q) = ty else {
        return None;
    };
    let bound = rational(bound).ok()?;
    let (below, at_minimum) = match q.unit {
        Unit::SharesPerLot(_) => (bound < 1.into(), bound == 1.into()),
        Unit::Price(..) => (bound <= 0.into(), false),
        _ => return None,
    };
    match op {
        Comparison::Greater if below => Some(true),
        Comparison::AtLeast if below || at_minimum => Some(true),
        Comparison::Less if below || at_minimum => Some(false),
        Comparison::AtMost | Comparison::Equal if below => Some(false),
        _ => None,
    }
}
