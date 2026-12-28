use millrace_bytecode::procedure::{Code, Instruction as I};
use millrace_execution_ir::procedure::{ProcedurePlan, Step};

pub fn emit_procedures(plan: &ProcedurePlan, limit: usize) -> Option<Code<'_>> {
    let mut remaining = limit;
    let mut routines = Vec::with_capacity(plan.routines.len());

    for f in &plan.routines {
        remaining = remaining.checked_sub(f.steps.len())?;

        let mut body = Vec::with_capacity(f.steps.len());

        for (_, step) in &f.steps {
            let u = |n: usize| u32::try_from(n).ok();

            body.push(match *step {
                Step::Set(i, _) => I::Eval(u(i)?),
                Step::Assert(i, _) => I::Assert(u(i)?),
                Step::Return(i) => I::Return(u(i)?),
                Step::Unless(i, j) => I::Unless(u(i)?, u(j)?),
                Step::While { test, exit, .. } => I::While(u(test)?, u(exit)?),
                Step::Jump(i) | Step::Resume(i) => I::Jump(u(i)?),
                Step::Leave(to, n) => I::Leave(u(to)?, u(n)?),
                Step::Iterate { item, exit, .. } => I::Iterate(u(item)?, u(exit)?),
                Step::Advance(i) => I::Advance(u(i)?),
            })
        }

        routines.push(body.into_boxed_slice())
    }

    Some(Code { plan, routines })
}
