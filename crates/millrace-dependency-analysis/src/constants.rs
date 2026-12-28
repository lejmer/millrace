use millrace_expression_ir::routine::{Action, Operation, Routines, Statement};

/// Visit well-typed definitions in dependency order, returning the closing
/// reference on a cycle. Discard partial order on failure.
/// Check both arms even when the branch condition is known. Calls use the
/// procedure recursion policy and do not constitute definition edges.
pub fn visit_definitions(program: &Routines, mut visit: impl FnMut(usize)) -> Option<&Statement> {
    enum Visit<'a> {
        Read(&'a Statement),
        Finish(usize),
    }

    fn enqueue<'a>(body: &'a [Statement], pending: &mut Vec<Visit<'a>>) {
        for statement in body.iter().rev() {
            match &statement.action {
                Action::Set(_, Operation::Constant(_)) => pending.push(Visit::Read(statement)),
                Action::If { yes, no, .. } => {
                    enqueue(no, pending);
                    enqueue(yes, pending);
                }
                Action::Block { body, .. } | Action::While { body, .. } | Action::For { body, .. } => {
                    enqueue(body, pending)
                }
                _ => {}
            }
        }
    }

    let mut pending = Vec::new();
    let mut state = vec![0u8; program.entries.len()];

    for (id, routine) in program.entries.iter().enumerate() {
        if state[id] != 0 {
            continue;
        }

        state[id] = 1;
        pending.push(Visit::Finish(id));
        enqueue(&routine.body, &mut pending);

        while let Some(step) = pending.pop() {
            match step {
                Visit::Finish(i) => {
                    state[i] = 2;
                    visit(i);
                }
                Visit::Read(s) => {
                    let Action::Set(_, Operation::Constant(i)) = s.action else {
                        unreachable!()
                    };

                    match state[i] {
                        2 => continue,
                        1 => return Some(s),
                        _ => {
                            state[i] = 1;
                            pending.push(Visit::Finish(i));
                            enqueue(&program.entries[i].body, &mut pending);
                        }
                    }
                }
            }
        }
    }

    None
}
