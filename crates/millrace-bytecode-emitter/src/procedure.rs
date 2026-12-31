use millrace_bytecode::procedure::{Code, Instruction as I};
use millrace_execution_ir::procedure::{ProcedurePlan, Step};

pub fn emit_procedures(plan: &ProcedurePlan, limit: usize) -> Option<Code<'_>> {
    let mut remaining = limit;
    let mut routines = Vec::with_capacity(plan.routines.len());

    for f in &plan.routines {
        remaining = remaining.checked_sub(f.steps.len())?;

        let mut body = Vec::with_capacity(f.steps.len());

        for (_, step) in &f.steps {
            body.push(match step {
                Step::Set(..) => I::Eval,
                Step::Assert(..) => I::Assert,
                Step::Return(_) => I::Return,
                Step::Unless(..) => I::Unless,
                Step::While { .. } => I::While,
                Step::Jump(_) | Step::Resume(_) => I::Jump,
                Step::Leave(..) => I::Leave,
                Step::Iterate { .. } => I::Iterate,
                Step::Advance(_) => I::Advance,
            })
        }

        routines.push(body.into_boxed_slice())
    }

    Some(Code { plan, routines })
}
