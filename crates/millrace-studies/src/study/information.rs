//! Information follows demand, including control inputs. A failed proof
//! cannot be used to establish a negative dependency.
use super::{BoundModel, Case, Cell, Code, E, InputId, Issue, Producer, Read, Study, cell};
use millrace_experiments::cases::numeric;
use millrace_expression_ir::{BinaryOperator, ExpressionIr as Expr, OperandIr as Arg};
use millrace_model_ir::{
    InputIr,
    information::{Information, Origin, Restriction},
    study::{Arm, Term},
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
            _ => {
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

    fn enabled(&self, check: &Information) -> Option<bool> {
        let Some(index) = check.guard else {
            return Some(true);
        };

        let guard = *self.study.guards.get(index)?;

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

    fn enforce(&self, check: &Information, scratch: &mut Scratch) -> Result<bool, Issue> {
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
                        if let Some(Cell::Bool(b)) = self.scalar(guard, check.term.arm) {
                            pending.push(if b {
                                when_true
                            } else {
                                when_false
                            });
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

        if witness.is_none() && unknown {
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

pub fn check(model: &BoundModel, study: &Study) -> Result<(), Issue> {
    pending(model, study).map(|_| ())
}

pub(super) fn pending(model: &BoundModel, study: &Study) -> Result<Vec<usize>, Issue> {
    let ctx = Context { model, study, case: None };
    let mut scratch = Scratch::default();
    let mut deferred = vec![];

    for (i, check) in study.information.iter().enumerate() {
        let proved = match ctx.enabled(check) {
            Some(false) => true,
            Some(true) => ctx.enforce(check, &mut scratch)?,
            None => false,
        };

        if !proved {
            if check.mandatory {
                return Err(Issue::new(check.site, E::Existing(Code::UnprovenRequirement)));
            }

            deferred.push(i);
        }
    }

    Ok(deferred)
}

pub(super) fn enforce(
    model: &BoundModel,
    study: &Study,
    case: &Case,
    check: &Information,
    scratch: &mut Scratch,
) -> Result<(), Issue> {
    if !(Context { model, study, case: Some(case) }).enforce(check, scratch)? {
        return Err(Issue::new(check.site, E::Existing(Code::UnprovenRequirement)));
    }

    Ok(())
}
