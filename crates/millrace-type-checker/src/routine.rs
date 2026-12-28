mod collections;

pub use collections::collection_warnings;

use crate::intrinsic::{known_int, result_type};
use millrace_expression_ir::routine::{Action, Data, Operation, Routine, Routines, Statement};
use millrace_numerics::{Number, Shape};
use millrace_source::SourceSpan;
use millrace_symbols::{Domain, Type};
use std::collections::{BTreeMap, BTreeSet};

pub struct Checked<'a>(pub(crate) &'a Routines);

impl<'a> Checked<'a> {
    pub fn routines(&self) -> &'a Routines {
        self.0
    }
}

#[derive(Clone, Copy, Debug)]
pub enum RoutineError {
    Invalid(Option<SourceSpan>),
    Cycle(SourceSpan),
}

impl RoutineError {
    pub fn diagnostic(self, site: SourceSpan) -> millrace_diagnostics::Issue {
        use millrace_diagnostics::{Issue, IssueKind};

        match self {
            Self::Invalid(at) => Issue::new(at.unwrap_or(site), IssueKind::TypeMismatch),
            Self::Cycle(at) => Issue::new(at, IssueKind::Cycle),
        }
    }
}

pub fn check(p: &Routines, visit: impl FnMut(usize)) -> Result<Checked<'_>, RoutineError> {
    validate(p).map_err(RoutineError::Invalid)?;

    if let Some(s) = millrace_dependency_analysis::visit_definitions(p, visit) {
        return Err(RoutineError::Cycle(s.site));
    }

    Ok(Checked(p))
}

fn validate(p: &Routines) -> Result<(), Option<SourceSpan>> {
    for (_, id) in &p.roots {
        if p.entries.get(*id).is_none_or(|f| !f.parameters.is_empty()) {
            return Err(None);
        }
    }

    for f in &p.entries {
        if !f.callable && !f.parameters.is_empty()
            || f.parameters.len() > f.slots.len()
            || !f.parameters.iter().zip(&f.slots).all(|((_, v, _), ty)| v == ty)
        {
            return Err(None);
        }

        let mut init = (0..f.parameters.len()).collect();

        if !block(p, f, &f.body, &mut init, &mut BTreeMap::new(), &mut vec![])? {
            return Err(f.body.last().map(|s| s.site));
        }
    }

    Ok(())
}

fn block(
    p: &Routines,
    f: &Routine,
    body: &[Statement],
    init: &mut BTreeSet<usize>,
    known: &mut BTreeMap<usize, i64>,
    targets: &mut Vec<usize>,
) -> Result<bool, Option<SourceSpan>> {
    let mut returned = false;

    for s in body {
        let error = Some(s.site);

        if returned {
            return Err(error);
        }

        let read = |i: &usize| f.slots.get(*i).filter(|_| init.contains(i)).ok_or(error);

        match &s.action {
            Action::Set(dst, op) => {
                let t = f.slots.get(*dst).ok_or(error)?;
                let mut fixed = None;

                let ok = match op {
                    Operation::Literal(Data::Absent) => matches!(t, Type::Nullable(_)),
                    Operation::Wrap(i) => matches!(t,Type::Nullable(inner) if **inner==*read(i)?),
                    Operation::Present(i) => *t == Type::Bool && matches!(read(i)?, Type::Nullable(_)),
                    Operation::Payload(i) => matches!(read(i)?,Type::Nullable(inner) if **inner==*t),
                    Operation::Origin => matches!(t,Type::Point(p) if p.displacement.displacement()),
                    Operation::Port(i) => f.parameters.is_empty() && p.ports.get(*i) == Some(t),
                    Operation::PerSecond(i) => t == &Type::rate() && read(i)? == &Type::number(Domain::Real),
                    Operation::Copy(i) => crate::assignable(t, read(i)?),
                    Operation::Constant(i) => p.entries.get(*i).is_some_and(|r| !r.callable && &r.result == t),
                    Operation::Literal(Data::Callable(i)) => {
                        let Some(r) = p.entries.get(*i) else {
                            return Err(error);
                        };

                        let Type::Callable(ps, out) = t else {
                            return Err(error);
                        };

                        r.callable && &r.parameters == ps && **out == r.result
                    }
                    Operation::Literal(Data::Variant(v)) => {
                        matches!(t,Type::Enum(e) if v.owner==e.identity && e.variants.get(&v.label)==Some(v))
                    }
                    Operation::Literal(Data::Bool(_)) => *t == Type::Bool,
                    Operation::Literal(Data::Num(n)) => {
                        if let Number::Int(i) = n {
                            fixed = Some(*i)
                        }

                        matches!(t, Type::Number(d, _) if *d == n.domain())
                    }
                    Operation::Literal(_) => false,
                    Operation::Call { callee, arguments } => {
                        let Type::Callable(params, result) = read(callee)? else {
                            return Err(error);
                        };

                        arguments.len() == params.len()
                            && **result == *t
                            && arguments
                                .iter()
                                .zip(params.iter())
                                .all(|(i, (_, ty, _))| read(i).is_ok_and(|v| crate::assignable(ty, v)))
                    }
                    Operation::Apply(op, a, d) => {
                        let args = a.iter().map(read).collect::<Result<Vec<_>, _>>()?;
                        let rhs = a.get(1).and_then(|i| known.get(i)).copied();
                        let result = result_type(*op, &args, rhs).ok_or(error)?;

                        if let Some(x) = known.get(&a[0]) {
                            fixed = known_int(*op, *x, rhs)
                        }

                        *t == result && *d == t.storage_domain()
                    }
                    Operation::Field(i, _) => {
                        let receiver = read(i)?;

                        matches!(receiver, Type::Nominal(..)) && millrace_symbols::known::collection(receiver).is_none()
                    }
                    Operation::Record(items) => {
                        for i in items {
                            read(i)?;
                        }

                        matches!(t, Type::Nominal(..))
                            && (items.is_empty() || millrace_symbols::known::collection(t).is_none())
                    }
                    Operation::Sequence(items) => {
                        let Type::Sequence(elem) = t else {
                            return Err(error);
                        };

                        items.iter().all(|i| read(i) == Ok(&**elem))
                    }
                    Operation::Array(shape, domain, items) => {
                        let (rows, cols) = shape.extents();

                        let elem = match (shape, t) {
                            (Shape::Column(n) | Shape::Row(n), Type::Vector(elem, axis, row))
                                if *row == matches!(shape, Shape::Row(_)) && axis.size().is_none_or(|m| m == *n) =>
                            {
                                elem
                            }
                            (Shape::Matrix(..), Type::Matrix(elem, a, b))
                                if a.size().is_none_or(|n| n == rows) && b.size().is_none_or(|m| m == cols) =>
                            {
                                elem
                            }
                            _ => return Err(error),
                        };

                        shape.count() == Ok(items.len())
                            && t.domain() == Some(*domain)
                            && items
                                .iter()
                                .enumerate()
                                .all(|(k, i)| read(i).is_ok_and(|ty| Some(ty) == elem.element(k)))
                    }
                };

                if let Some(v) = fixed {
                    known.insert(*dst, v);
                } else {
                    known.remove(dst);
                }

                if !ok {
                    return Err(error);
                }

                init.insert(*dst);
            }
            Action::Block { result, body } => {
                if *result >= f.slots.len() || init.contains(result) || targets.contains(result) {
                    return Err(error);
                }

                targets.push(*result);

                if !block(p, f, body, &mut init.clone(), &mut known.clone(), targets)? {
                    return Err(error);
                }

                targets.pop();
                init.insert(*result);
                known.remove(result);
            }
            Action::Yield(i, distance) => {
                let result = *targets.iter().rev().nth(*distance).ok_or(error)?;

                if f.slots[result] != *read(i)? {
                    return Err(error);
                }

                returned = true;
            }
            Action::Return(i) => {
                if !crate::assignable(&f.result, read(i)?) {
                    return Err(error);
                }

                returned = true;
            }
            Action::Assert(i, _) => {
                if *read(i)? != Type::Bool {
                    return Err(error);
                }
            }
            Action::If { test, yes, no } => {
                if *read(test)? != Type::Bool {
                    return Err(error);
                }

                let (mut a, mut b) = (init.clone(), init.clone());

                let l = block(p, f, yes, &mut a, &mut known.clone(), targets)?;
                let r = block(p, f, no, &mut b, &mut known.clone(), targets)?;

                returned = l && r;

                *init = if l {
                    b
                } else if r {
                    a
                } else {
                    a.retain(|v| b.contains(v));

                    a
                };
            }
            Action::While { test, prefix, body } => {
                let (head, tail) = body.split_at_checked(*prefix).ok_or(error)?;

                if head.is_empty() || head.iter().any(|s| !matches!(s.action, Action::Set(..))) {
                    return Err(error);
                }

                let mut local = init.clone();
                let mut constants = known.clone();

                block(p, f, head, &mut local, &mut constants, targets)?;

                if !local.contains(test) || f.slots.get(*test) != Some(&Type::Bool) {
                    return Err(error);
                }

                block(p, f, tail, &mut local, &mut constants, targets)?;
            }
            Action::For { item, source, end, body, .. } => {
                if *item >= f.slots.len() {
                    return Err(error);
                }

                let ty = read(source)?;

                if let Some(i) = end {
                    if ty != read(i)? || ty != &Type::number(Domain::Int) {
                        return Err(error);
                    }

                    if f.slots[*item] != *ty {
                        return Err(error);
                    }
                } else {
                    let (Type::Sequence(element) | Type::Vector(element, ..) | Type::Matrix(element, ..)) = ty else {
                        return Err(error);
                    };

                    if **element != f.slots[*item] || matches!(&**element, Type::Pattern(_)) {
                        return Err(error);
                    }
                }

                let mut local = init.clone();

                local.insert(*item);
                block(p, f, body, &mut local, &mut known.clone(), targets)?;
            }
        }
    }

    Ok(returned)
}
