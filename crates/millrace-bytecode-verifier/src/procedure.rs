use millrace_bytecode::procedure::{Code, Instruction as I};
use millrace_execution_ir::procedure::Step;

pub struct Verified<'a>(Code<'a>);

impl<'a> Verified<'a> {
    pub fn code(&self) -> &Code<'a> {
        &self.0
    }
}

pub fn verify_procedures(code: Code<'_>) -> Option<Verified<'_>> {
    verify_with_invariants(code, true)
}

pub fn verify_with_invariants(mut code: Code<'_>, optimize: bool) -> Option<Verified<'_>> {
    if code.plan.routines.len() != code.routines.len() {
        return None;
    }

    for (f, ops) in code.plan.routines.iter().zip(&code.routines) {
        if f.steps.len() != ops.len() || ops.is_empty() || f.parameters.len() > f.slots.len() {
            return None;
        }

        let valid = |i: usize| i < f.slots.len();
        let mut loops = Vec::<(usize, usize)>::new();
        let mut cycles = Vec::new();

        for (pc, ((_, s), op)) in f.steps.iter().zip(ops).enumerate() {
            let jump = |j: usize| pc < j && j <= ops.len();

            let ok = match (s, *op) {
                (Step::Set(i, _), I::Eval) | (Step::Return(i), I::Return) | (Step::Assert(i, _), I::Assert) => {
                    valid(*i)
                }
                (Step::Leave(to, count), I::Leave) => {
                    let exited = loops.iter().rev().take_while(|(_, end)| *end <= *to).count();

                    jump(*to) && *count != 0 && *count == exited
                }
                (Step::While { head, test, exit }, I::While) => {
                    cycles.push((*head, *exit, loops.len()));

                    *head < pc
                        && f.steps[*head..pc].iter().all(|(_, op)| matches!(op, Step::Set(..)))
                        && valid(*test)
                        && jump(*exit)
                }
                (Step::Resume(head), I::Jump) => cycles.pop() == Some((*head, pc + 1, loops.len())),
                (Step::Jump(to), I::Jump) => jump(*to),
                (Step::Unless(test, exit), I::Unless) => valid(*test) && jump(*exit),
                (Step::Iterate { item, exit, source, end, .. }, I::Iterate) => {
                    loops.push((pc, *exit));

                    valid(*item) && valid(*source) && end.is_none_or(valid) && jump(*exit)
                }
                (Step::Advance(to), I::Advance) => loops.pop() == Some((*to, pc + 1)),
                _ => false,
            };

            if !ok {
                return None;
            }
        }

        if !loops.is_empty() || !cycles.is_empty() {
            return None;
        }
    }

    if optimize {
        for (f, ops) in code.plan.routines.iter().zip(&mut code.routines) {
            millrace_control_flow::loops::invariants(f, |pc| {
                if let I::Eval = ops[pc] {
                    ops[pc] = I::Invariant
                }
            });
        }
    }

    Some(Verified(code))
}
