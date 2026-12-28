//! Discharge information clauses before lowering. Ordinary programs keep
//! the borrowed IR. Checked programs pay for proof work only at compile time.
//! Residual checks use existing Boolean slots and ordinary checked branches.
mod paths;

use super::{Action, Data, Operation, RoutineError, Routines, Statement, Type};
use millrace_expression_ir::routine::FlowCheck;
use std::borrow::Cow;

type Result<T> = std::result::Result<T, RoutineError>;

fn walk(body: &[Statement], visit: &mut impl FnMut(&Statement, &FlowCheck) -> Result<()>) -> Result<()> {
    for s in body {
        match &s.action {
            Action::Information(test) => visit(s, test)?,
            Action::If { yes, no, .. } => {
                walk(yes, visit)?;
                walk(no, visit)?;
            }
            Action::Block { body, .. } | Action::While { body, .. } | Action::For { body, .. } => walk(body, visit)?,
            _ => {}
        }
    }

    Ok(())
}

pub(super) fn discharge(p: &Routines, checks: Vec<usize>) -> Result<Cow<'_, Routines>> {
    let mut rewritten = Cow::Borrowed(p);
    let mut budget = 1_000_000;

    for id in checks {
        let routine = &p.entries[id];
        let mut replacements = Vec::new();
        let scratch = routine.slots.len();
        let mut residual = false;

        walk(&routine.body, &mut |s, test| {
            let mut cases = paths::violations(p, id, s, test, &mut budget)?;
            let mut code = Vec::new();

            for terms in cases.drain(..) {
                residual = true;

                let mut branch = vec![
                    Statement {
                        site: s.site,
                        action: Action::Set(scratch, Operation::Literal(Data::Bool(false))),
                    },
                    Statement {
                        site: s.site,
                        action: Action::Assert(scratch, false),
                    },
                ];

                for (test, positive) in terms.into_iter().rev() {
                    let (yes, no) = if positive {
                        (branch, vec![])
                    } else {
                        (vec![], branch)
                    };

                    branch = vec![Statement { site: s.site, action: Action::If { test, yes, no } }];
                }

                code.extend(branch);
            }

            replacements.push(code);

            Ok(())
        })?;

        if replacements.is_empty() {
            continue;
        }

        let entry = &mut rewritten.to_mut().entries[id];

        if residual {
            entry.slots.push(Type::Bool);
        }

        replace(&mut entry.body, &mut replacements.into_iter());
    }

    if let Cow::Owned(ir) = &rewritten {
        // A residual may only reference slots definitely initialized at
        // this use site. Never read a temporary private to another arm.
        super::validate(ir).map_err(RoutineError::Invalid)?;
    }

    Ok(rewritten)
}

fn replace(body: &mut Vec<Statement>, changes: &mut impl Iterator<Item = Vec<Statement>>) {
    for mut s in std::mem::take(body) {
        match &mut s.action {
            Action::Information(_) => {
                body.extend(changes.next().expect("aligned with the immutable walk"));
                continue;
            }
            Action::If { yes, no, .. } => {
                replace(yes, changes);
                replace(no, changes);
            }
            Action::Block { body, .. } | Action::While { body, .. } | Action::For { body, .. } => {
                replace(body, changes)
            }
            _ => {}
        }

        body.push(s);
    }
}
