use millrace_diagnostics::{Issue, IssueKind};
use millrace_execution_ir::procedure::{ProcedurePlan, Step};
use millrace_expression_ir::routine::{Builtin as B, CollectionOp as C, Operation as Op};
use millrace_symbols::{Domain, Type};

fn approximate(t: &Type) -> bool {
    match t {
        Type::Nullable(inner) | Type::Sequence(inner) => approximate(inner),
        _ => matches!(t.storage_domain(), Some(Domain::Real | Domain::Complex)),
    }
}

/// A lint on the insertion site. Only suppress a warning for a direct
/// literal or explicit grid operation. Never change key equivalence.
pub fn collection_warnings(plan: &ProcedurePlan) -> Vec<Issue> {
    let mut warnings = Vec::new();

    for routine in &plan.routines {
        let mut intentional: Option<Vec<bool>> = None;

        for (site, step) in &routine.steps {
            let Step::Set(_, Op::Apply(B::Collection(C::Put | C::Include), args, _)) = step else {
                continue;
            };

            let key = args[1];

            if !approximate(&routine.slots[key]) {
                continue;
            }

            // An expression gets a fresh slot. Mutable locals are written
            // by copies, so they cannot inherit a literal exemption.
            let flags = intentional.get_or_insert_with(|| {
                let mut flags = vec![false; routine.slots.len()];

                for (_, step) in &routine.steps {
                    if let Step::Set(slot, Op::Literal(_) | Op::Apply(B::Grid(_), ..)) = step {
                        flags[*slot] = true;
                    }
                }

                flags
            });

            if !flags[key] {
                warnings.push(Issue::new(*site, IssueKind::ApproximateKey));
            }
        }
    }

    warnings
}
