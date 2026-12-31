//! Information follows demand, including control inputs. A failed proof
//! cannot be used to establish a negative dependency.
use super::{BoundModel, Case, Cell, Code, E, InputId, Issue, Producer, Read, Study, cell};
use millrace_experiments::cases::numeric;
use millrace_expression_ir::{BinaryOperator, Comparison, ExpressionIr as Expr, OperandIr as Arg};
use millrace_model_ir::{
    InputIr,
    information::{Information, Origin, Restriction},
    study::{Arm, Term, Test},
};
use millrace_symbols::BindingSource;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Scratch {
    pending: Vec<Arg>,
    visited: HashSet<millrace_core::ExpressionId>,
}

struct Context<'a> {
    model: &'a BoundModel,
    study: &'a Study,
    case: Option<&'a Case>,
}

impl Context<'_> {
    fn value(&self, id: InputId, arm: Arm) -> Option<Cell> {
        if let Some(case) = self.case {
            let trial = if arm == Arm::Treatment {
                case.treatment.as_ref()?
            } else {
                &case.baseline
            };

            if let Some(&v) = trial.inputs.get(&id) {
                return Some(v);
            }
        }

        let literal = match self.study.producers.get(&id) {
            Some((Producer::Fixed(v), _)) => *v,
            Some((Producer::Intervention { baseline, treatment }, _)) if arm != Arm::Shared => {
                if arm == Arm::Baseline {
                    *baseline
                } else {
                    *treatment
                }
            }
            Some(_) => return None,
            None => {
                let InputIr::Direct(binding) = self.model.ir.inputs.get(&id)? else {
                    return None;
                };

                let BindingSource::Fixed(v) = binding.source else {
                    return None;
                };

                v
            }
        };

        cell(literal, self.study.site).ok()
    }

    fn scalar(&self, arg: Arg, arm: Arm) -> Option<Cell> {
        match arg {
            Arg::Input(id) => self.value(id, arm),
            Arg::Expression(id) => match self.model.ir.expressions.get(&id)? {
                Expr::Zero(_) => Some(Cell::Int(0)),
                Expr::One => Some(Cell::Int(1)),
                Expr::Binary { op: BinaryOperator::Greater, left, right } => {
                    let atom = |a| match a {
                        Arg::Input(i) => self.value(i, arm).and_then(numeric),
                        Arg::Expression(i) => match self.model.ir.expressions.get(&i)? {
                            Expr::Zero(_) => Some(0.into()),
                            Expr::One => Some(1.into()),
                            _ => None,
                        },
                    };

                    Some(Cell::Bool(atom(*left)? > atom(*right)?))
                }
                _ => None,
            },
        }
    }

    fn test(&self, guard: Test) -> Option<bool> {
        let value = |t: Term| match t.read {
            Read::Fixed(v) => cell(v, guard.site).ok(),
            Read::Port(i) => self.value(i, t.arm),
            Read::Output(_) => None,
        };

        let (a, b) = (value(guard.left)?, value(guard.right)?);

        match (a, b) {
            (Cell::Bool(x), Cell::Bool(y)) => Some(guard.relation.holds(x, y)),
            _ => Some(guard.relation.holds(numeric(a)?, numeric(b)?)),
        }
    }

    fn enabled(&self, guard: Option<usize>) -> Option<bool> {
        match guard {
            Some(i) => self.test(*self.study.guards.get(i)?),
            None => Some(true),
        }
    }

    /// The scheduler evaluates guards first. Only postconditions may rely
    /// on passed requirements and filters. A sibling postcondition, unused
    /// premise or candidate hypothesis is never an established fact.
    fn established(&self, check: &Information) -> impl Iterator<Item = Test> + '_ {
        let guard = check.guard.and_then(|i| self.study.guards.get(i)).copied();
        let post = check.post;

        let conditions = self.study.requirements.iter().filter_map(move |o| {
            if !post || o.post {
                return None;
            }

            let same = o
                .guard
                .and_then(|i| self.study.guards.get(i))
                .zip(guard)
                .is_some_and(|(a, b)| a.left == b.left && a.right == b.right && a.relation == b.relation);

            (same || self.enabled(o.guard) == Some(true)).then_some(o.predicate)
        });

        guard
            .into_iter()
            .chain(conditions)
            .chain(self.study.filters.iter().copied().filter(move |_| post))
    }

    fn branch(&self, arg: Arg, check: &Information) -> Option<bool> {
        let arm = check.term.arm;

        if let Some(Cell::Bool(value)) = self.scalar(arg, arm) {
            return Some(value);
        }

        let matches = |a: Arg, t: Term| match (a, t.read) {
            (Arg::Input(i), Read::Port(j)) => i == j && (t.arm == arm || t.arm == Arm::Shared),
            (_, Read::Fixed(v)) => self
                .scalar(a, arm)
                .and_then(numeric)
                .zip(cell(v, self.study.site).ok().and_then(numeric))
                .is_some_and(|(x, y)| x == y),
            _ => false,
        };

        self.established(check).find_map(|test| {
            let Test { left, relation, right, .. } = test;

            match arg {
                Arg::Input(_) if relation == Comparison::Equal => {
                    let Read::Fixed(literal) = (if matches(arg, left) {
                        right
                    } else if matches(arg, right) {
                        left
                    } else {
                        return None;
                    })
                    .read
                    else {
                        return None;
                    };

                    let Cell::Bool(value) = cell(literal, test.site).ok()? else {
                        return None;
                    };

                    Some(value)
                }
                Arg::Expression(id) => {
                    let Expr::Binary { op: BinaryOperator::Greater, left: a, right: b } =
                        *self.model.ir.expressions.get(&id)?
                    else {
                        return None;
                    };

                    let relation = if matches(a, left) && matches(b, right) {
                        relation
                    } else if matches(a, right) && matches(b, left) {
                        relation.reverse()
                    } else {
                        return None;
                    };

                    match relation {
                        Comparison::Greater => Some(true),
                        Comparison::AtLeast => None,
                        _ => Some(false),
                    }
                }
                _ => None,
            }
        })
    }

    fn matches(&self, id: InputId, origin: Origin) -> bool {
        if let Origin::Port(port) = origin {
            return port == id;
        }

        let Some((Producer::Observation { query, .. }, _)) = self.study.producers.get(&id) else {
            return false;
        };

        match origin {
            Origin::Source(site) => query.source.site == site,
            Origin::Partition(site) => query.partition.as_ref().is_some_and(|p| p.site == site),
            Origin::Port(_) => false,
        }
    }

    /// Return true for a witness to an existential dependency or a
    /// counterexample to a universal restriction.
    fn witness(&self, id: InputId, r: &Restriction) -> bool {
        match r {
            Restriction::Depends(origin) => self.matches(id, *origin),
            Restriction::Only(allowed) => {
                let empirical = matches!(self.study.producers.get(&id), Some((Producer::Observation { .. }, _)));

                let variable = matches!(
                    self.study.producers.get(&id),
                    Some((Producer::Interval { .. } | Producer::Set(_) | Producer::Intervention { .. }, _))
                );

                (empirical || variable) && !allowed.iter().any(|o| self.matches(id, *o))
            }
            Restriction::Available(t) => {
                // Absence of a newer visible vintage is itself information.
                let Some((Producer::Observation { query, .. }, _)) = self.study.producers.get(&id) else {
                    return false;
                };

                query.source.frequency.elapsed(query.decision).is_none_or(|at| at > *t)
            }
        }
    }

    fn search(&self, check: &Information, scratch: &mut Scratch, possible: bool) -> Result<bool, Issue> {
        let Scratch { pending, visited } = scratch;

        pending.clear();
        visited.clear();

        let mut unknown = false;
        let mut witness = None;
        let missing = || Issue::new(check.site, E::Unsupported);

        match check.term.read {
            Read::Output(id) => {
                let root = self.model.ir.roots.get(&id).ok_or_else(missing)?;

                pending.push(Arg::Expression(*root));
            }
            Read::Port(id) => pending.push(Arg::Input(id)),
            Read::Fixed(_) => {}
        }

        while let Some(node) = pending.pop() {
            match node {
                Arg::Input(id) => {
                    if self.witness(id, &check.restriction) {
                        witness = Some(id);
                        break;
                    }
                }
                Arg::Expression(id) if visited.insert(id) => {
                    let op = *self.model.ir.expressions.get(&id).ok_or_else(missing)?;

                    if let Expr::If { guard, when_true, when_false } = op {
                        // Only the active arm contributes. The guard always does.
                        if let Some(b) = self.branch(guard, check) {
                            pending.push(if b {
                                when_true
                            } else {
                                when_false
                            });
                        } else if possible {
                            pending.extend([when_true, when_false]);
                        } else {
                            unknown = true;
                        }

                        pending.push(guard);
                    } else {
                        pending.extend(op.operands());
                    }
                }
                _ => {}
            }
        }

        // An unresolved branch can still exclude a dependency. Search
        // both alternatives only when the definite traversal found none.
        if unknown && witness.is_none() {
            return self.search(check, scratch, true);
        }

        if possible && witness.is_some() {
            return Ok(false);
        }

        let satisfied = matches!(check.restriction, Restriction::Depends(_)) == witness.is_some();

        if satisfied == check.negated {
            let mut issue = Issue::new(check.site, E::Existing(Code::RequirementViolated));

            if let Some(id) = witness {
                if let Some((_, site)) = self.study.producers.get(&id) {
                    issue = issue.with_related(*site);
                }

                if let Some(site) = self.model.port_sites.get(&id) {
                    issue = issue.with_related(*site);
                }
            }

            return Err(issue);
        }

        Ok(true)
    }
}

/// One entry per authored use. The borrowed selection prevents applying
/// a proof to another revision, binding, or intervention.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Discharge {
    Inactive,
    Established,
    PerCase,
}

pub struct InformationPlan<'a> {
    pub(super) model: &'a BoundModel,
    pub(super) study: &'a Study,
    evidence: Vec<Discharge>,
}

impl InformationPlan<'_> {
    pub fn obligations(&self) -> impl Iterator<Item = (&Information, Discharge)> {
        self.study.information.iter().zip(self.evidence.iter().copied())
    }

    pub(super) fn residual(&self) -> impl Iterator<Item = usize> + '_ {
        self.evidence
            .iter()
            .enumerate()
            .filter_map(|(i, d)| (*d == Discharge::PerCase).then_some(i))
    }
}

pub fn check(model: &BoundModel, study: &Study) -> Result<(), Issue> {
    analyze_information(model, study).map(|_| ())
}

pub fn analyze_information<'a>(model: &'a BoundModel, study: &'a Study) -> Result<InformationPlan<'a>, Issue> {
    if let Some(site) = study.origins.mismatch(study) {
        return Err(Issue::new(site, E::Existing(Code::RequirementViolated)));
    }

    let ctx = Context { model, study, case: None };
    let mut scratch = Scratch::default();
    let mut evidence = Vec::with_capacity(study.information.len());

    // Rust and generated selections can bypass the text binder.
    for (guard, site) in study
        .requirements
        .iter()
        .map(|o| (o.guard, o.predicate.site))
        .chain(study.information.iter().map(|o| (o.guard, o.site)))
    {
        if guard.is_some_and(|id| id >= study.guards.len()) {
            return Err(Issue::new(site, E::Existing(Code::InvalidExperiment)));
        }
    }

    for check in &study.information {
        let enabled = ctx.enabled(check.guard);

        let status = if enabled == Some(false)
            || (check.post && ctx.established(check).any(|fact| ctx.test(fact) == Some(false)))
        {
            Discharge::Inactive
        } else {
            match ctx.search(check, &mut scratch, false) {
                Ok(true) => Discharge::Established,
                Err(issue) if enabled == Some(true) => return Err(issue),
                _ if check.mandatory => return Err(Issue::new(check.site, E::Existing(Code::UnprovenRequirement))),
                _ => Discharge::PerCase,
            }
        };

        evidence.push(status);
    }

    Ok(InformationPlan { model, study, evidence })
}

pub(super) fn enforce(
    model: &BoundModel,
    study: &Study,
    case: &Case,
    check: &Information,
    scratch: &mut Scratch,
) -> Result<(), Issue> {
    if !(Context { model, study, case: Some(case) }).search(check, scratch, false)? {
        return Err(Issue::new(check.site, E::Existing(Code::UnprovenRequirement)));
    }

    Ok(())
}
