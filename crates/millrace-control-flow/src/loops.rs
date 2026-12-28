//! Prove lazy loop invariants. Each successful first demand initializes
//! a frame-local cell. A bypassed loop or branch initializes nothing.
use millrace_execution_ir::procedure::{Procedure, Step};
use millrace_expression_ir::routine::{Builtin, Operation as Op};

pub fn invariants(f: &Procedure, mut found: impl FnMut(usize)) {
    if !f.steps.iter().any(|(_, s)| matches!(s, Step::Advance(_) | Step::Resume(_))) {
        return;
    }

    let mut writes = vec![0u8; f.slots.len()];

    if f.parameters.len() > writes.len() {
        return;
    }

    writes[..f.parameters.len()].fill(1);

    for (_, s) in &f.steps {
        if let Step::Set(i, _) | Step::Iterate { item: i, .. } = s {
            let Some(n) = writes.get_mut(*i) else {
                return;
            };

            *n = n.saturating_add(1)
        }
    }

    let mut stable = vec![false; writes.len()];

    for (i, &n) in writes[..f.parameters.len()].iter().enumerate() {
        stable[i] = n == 1
    }

    let mut depth = 0usize;

    for (pc, (_, s)) in f.steps.iter().enumerate() {
        match s {
            Step::Iterate { .. } | Step::While { .. } => depth += 1,
            Step::Advance(_) | Step::Resume(_) => depth = depth.saturating_sub(1),
            Step::Set(i, op) if writes[*i] == 1 => {
                let known = |j: &usize| stable.get(*j) == Some(&true);

                stable[*i] = match op {
                    Op::Literal(_) | Op::Port(_) => true,
                    Op::Copy(j) => known(j),
                    // Solves and other evidence-producing operations must repeat.
                    Op::Apply(
                        Builtin::Add
                        | Builtin::Sub
                        | Builtin::Mul
                        | Builtin::Div
                        | Builtin::Floor
                        | Builtin::Neg
                        | Builtin::Max
                        | Builtin::Min
                        | Builtin::Eq,
                        args,
                        _,
                    ) => args.iter().all(known),
                    _ => false,
                };

                if depth != 0 && stable[*i] {
                    found(pc)
                }
            }
            _ => {}
        }
    }
}
