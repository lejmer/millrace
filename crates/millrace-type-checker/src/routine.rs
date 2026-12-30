mod collections;
mod information;
pub mod inputs;
pub mod interpretation;
pub mod sampling;
pub mod selections;

pub use collections::collection_warnings;

use crate::intrinsic::{known_int, result_type};
use millrace_expression_ir::routine::{Action, Data, Operation, Routine, Routines, Statement};
use millrace_numerics::{Number, Shape};
use millrace_source::SourceSpan;
use millrace_symbols::{Domain, Type};
use std::collections::{BTreeMap, BTreeSet};

pub struct Checked<'a>(std::borrow::Cow<'a, Routines>);

impl<'a> Checked<'a> {
    pub fn routines(&self) -> &Routines {
        &self.0
    }
}

#[derive(Clone, Copy, Debug)]
pub enum RoutineError {
    Invalid(Option<SourceSpan>),
    Cycle(SourceSpan),
    Information(SourceSpan),
    Limit(SourceSpan),
}

impl RoutineError {
    pub fn diagnostic(self, site: SourceSpan) -> millrace_diagnostics::Issue {
        use millrace_diagnostics::{Issue, IssueKind};

        match self {
            Self::Invalid(at) => Issue::new(at.unwrap_or(site), IssueKind::TypeMismatch),
            Self::Information(at) => Issue::new(at, IssueKind::Contract),
            Self::Limit(at) => Issue::new(at, IssueKind::ResourceLimit),
            Self::Cycle(at) => Issue::new(at, IssueKind::Cycle),
        }
    }
}

pub fn check(p: &Routines, visit: impl FnMut(usize)) -> Result<Checked<'_>, RoutineError> {
    let checks = validate(p).map_err(RoutineError::Invalid)?;

    if let Some(s) = millrace_dependency_analysis::visit_definitions(p, visit) {
        return Err(RoutineError::Cycle(s.site));
    }

    information::discharge(p, checks).map(Checked)
}

#[derive(Default)]
struct Boundaries {
    targets: Vec<usize>,
    information: bool,
}

fn validate(p: &Routines) -> Result<Vec<usize>, Option<SourceSpan>> {
    for (_, id) in &p.roots {
        if p.entries.get(*id).is_none_or(|f| !f.parameters.is_empty()) {
            return Err(None);
        }
    }

    let mut checks = vec![];

    for (id, f) in p.entries.iter().enumerate() {
        if !f.callable && !f.parameters.is_empty()
            || f.parameters.len() > f.slots.len()
            || !f.parameters.iter().zip(&f.slots).all(|((_, v, _), ty)| v == ty)
        {
            return Err(None);
        }

        let mut init = (0..f.parameters.len()).collect();

        let mut context = Boundaries::default();

        if !block(p, f, &f.body, &mut init, &mut BTreeMap::new(), &mut context)? {
            return Err(f.body.last().map(|s| s.site));
        }

        if context.information {
            checks.push(id);
        }
    }

    Ok(checks)
}

fn block(
    p: &Routines,
    f: &Routine,
    body: &[Statement],
    init: &mut BTreeSet<usize>,
    known: &mut BTreeMap<usize, i64>,
    context: &mut Boundaries,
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
                    Operation::Port(i) => p.ports.get(*i) == Some(t),
                    Operation::IntegerDraw { port, low, high } => {
                        *t == Type::number(Domain::Int)
                            && p.ports.get(*port) == Some(t)
                            && read(low)? == t
                            && read(high)? == t
                    }
                    Operation::PerSecond(i) => t == &Type::rate() && read(i)? == &Type::number(Domain::Real),
                    Operation::Copy(i) => crate::assignable(t, read(i)?),
                    Operation::Constant(i) => p.entries.get(*i).is_some_and(|r| !r.callable && &r.result == t),
                    Operation::Literal(Data::Callable(i)) => {
                        let Some(r) = p.entries.get(*i) else {
                            return Err(error);
                        };

                        let (Type::Callable(ps, out) | Type::Model(ps, out)) = t else {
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
                    Operation::Interpret { model, targets } => {
                        let (Type::Model(inputs, source), Type::Model(outputs, result)) = (read(model)?, t) else {
                            return Err(error);
                        };

                        if inputs.len() != outputs.len() || targets.windows(2).any(|p| p[0].0 >= p[1].0) {
                            return Err(error);
                        }

                        for &(from, to) in targets.iter() {
                            let a = p.entries.get(from).ok_or(error)?;
                            let b = p.entries.get(to).ok_or(error)?;

                            if !a.callable
                                || !b.callable
                                || a.result != **source
                                || b.result != **result
                                || a.parameters.len() != b.parameters.len()
                            {
                                return Err(error);
                            }

                            let mut free = 0;

                            for (left, right) in a.parameters.iter().zip(b.parameters.iter()) {
                                if inputs.get(free) == Some(left) && outputs.get(free) == Some(right) {
                                    free += 1;
                                } else if left != right {
                                    return Err(error);
                                }
                            }

                            if free != inputs.len() {
                                return Err(error);
                            }
                        }

                        true
                    }
                    Operation::Bind { model, values } => {
                        let (Type::Model(params, result), Type::Model(rest, out)) = (read(model)?, t) else {
                            return Err(error);
                        };

                        let mut supplied = BTreeSet::new();

                        if values.windows(2).any(|pair| pair[0].0 >= pair[1].0) {
                            return Err(error);
                        }

                        for (i, slot) in values {
                            if !supplied.insert(*i) || !crate::assignable(&params.get(*i).ok_or(error)?.1, read(slot)?)
                            {
                                return Err(error);
                            }
                        }

                        result == out
                            && !values.is_empty()
                            && params
                                .iter()
                                .enumerate()
                                .filter(|(i, _)| !supplied.contains(i))
                                .map(|(_, x)| x)
                                .eq(rest.iter())
                    }
                    Operation::Call { callee, arguments } => {
                        let (Type::Callable(params, result) | Type::Model(params, result)) = read(callee)? else {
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
                    Operation::Field(i, j) if matches!(read(i)?, Type::Tuple(_)) => {
                        matches!(read(i)?,Type::Tuple(items) if items.get(*j)==Some(t))
                    }
                    Operation::Field(i, _) => {
                        let receiver = read(i)?;

                        matches!(receiver, Type::Nominal(..)) && millrace_symbols::known::collection(receiver).is_none()
                    }
                    Operation::Record(items) if matches!(t, Type::Tuple(_)) => {
                        matches!(t,Type::Tuple(types) if types.len()==items.len() && items.iter().zip(types.iter()).all(|(i,ty)|read(i)==Ok(ty)))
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
                if *result >= f.slots.len() || init.contains(result) || context.targets.contains(result) {
                    return Err(error);
                }

                context.targets.push(*result);

                if !block(p, f, body, &mut init.clone(), &mut known.clone(), context)? {
                    return Err(error);
                }

                context.targets.pop();
                init.insert(*result);
                known.remove(result);
            }
            Action::Yield(i, distance) => {
                let result = *context.targets.iter().rev().nth(*distance).ok_or(error)?;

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
            Action::Information(test) => {
                context.information = true;
                use millrace_expression_ir::routine::FlowSource;
                read(&test.value)?;

                if let Some(guard) = test.guard
                    && read(&guard)? != &Type::Bool
                {
                    return Err(error);
                }

                if test.sources.is_empty()
                    || (!test.only && test.sources.len() != 1)
                    || test.sources.iter().any(|source| match source {
                        FlowSource::Parameter(i) => *i >= f.parameters.len(),
                        FlowSource::Definition(i) => p.entries.get(*i).is_none_or(|f| {
                            f.callable
                                || !f.body.iter().any(|s| {
                                    matches!(
                                        s.action,
                                        Action::Set(_, Operation::Port(_) | Operation::IntegerDraw { .. })
                                    )
                                })
                        }),
                    })
                {
                    return Err(error);
                }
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

                let l = block(p, f, yes, &mut a, &mut known.clone(), context)?;
                let r = block(p, f, no, &mut b, &mut known.clone(), context)?;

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

                block(p, f, head, &mut local, &mut constants, context)?;

                if !local.contains(test) || f.slots.get(*test) != Some(&Type::Bool) {
                    return Err(error);
                }

                block(p, f, tail, &mut local, &mut constants, context)?;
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
                block(p, f, body, &mut local, &mut known.clone(), context)?;
            }
        }
    }

    Ok(returned)
}
