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

        let valid = |i: u32| (i as usize) < f.slots.len();
        let mut loops = Vec::<(usize, usize)>::new();
        let mut cycles = Vec::new();

        for (pc, ((_, s), op)) in f.steps.iter().zip(ops).enumerate() {
            let jump = |j: u32| pc < (j as usize) && (j as usize) <= ops.len();

            let ok = match (s, *op) {
                (Step::Set(a, _), I::Eval(i))
                | (Step::Return(a), I::Return(i))
                | (Step::Assert(a, _), I::Assert(i)) => valid(i) && *a == i as usize,
                (Step::Leave(to, count), I::Leave(j, n)) => {
                    let exited = loops.iter().rev().take_while(|(_, end)| *end <= j as usize).count();

                    jump(j) && *to == j as usize && n != 0 && *count == n as usize && *count == exited
                }
                (Step::While { head, test, exit }, I::While(i, j)) => {
                    cycles.push((*head, *exit, loops.len()));

                    *head < pc
                        && f.steps[*head..pc].iter().all(|(_, op)| matches!(op, Step::Set(..)))
                        && *test == i as usize
                        && valid(i)
                        && jump(j)
                        && *exit == j as usize
                }
                (Step::Resume(head), I::Jump(j)) => {
                    *head == j as usize && cycles.pop() == Some((*head, pc + 1, loops.len()))
                }
                (Step::Jump(a), I::Jump(j)) => jump(j) && *a == j as usize,
                (Step::Unless(a, b), I::Unless(i, j)) => valid(i) && jump(j) && *a == i as usize && *b == j as usize,
                (Step::Iterate { item, exit, source, end, .. }, I::Iterate(i, j)) => {
                    loops.push((pc, *exit));

                    valid(i)
                        && *source < f.slots.len()
                        && end.is_none_or(|e| e < f.slots.len())
                        && jump(j)
                        && *item == i as usize
                        && *exit == j as usize
                }
                (Step::Advance(a), I::Advance(i)) => loops.pop() == Some((*a, pc + 1)) && *a == i as usize,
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
                if let I::Eval(i) = ops[pc] {
                    ops[pc] = I::Invariant(i)
                }
            });
        }
    }

    Some(Verified(code))
}
