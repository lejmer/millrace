use millrace_execution_ir::procedure::{Procedure, ProcedurePlan, Step};
use millrace_expression_ir::routine::{Action, Operation, Statement};
use millrace_source::SourceSpan;
use millrace_type_checker::routine::Checked;

pub fn lower_procedures(checked: Checked<'_>) -> ProcedurePlan {
    let ir = checked.routines();

    let routines = ir
        .entries
        .iter()
        .map(|f| {
            let mut steps = Vec::new();

            lower(&f.body, &mut steps, 0, None, &mut Vec::new());

            Procedure {
                name: f.name.clone(),
                callable: f.callable,
                parameters: f.parameters.clone(),
                slots: f.slots.clone(),
                result: f.result.clone(),
                steps,
            }
        })
        .collect();

    ProcedurePlan {
        ports: ir.ports.clone(),
        routines,
        roots: ir.roots.clone(),
    }
}

#[derive(Clone, Copy)]
struct Target {
    slot: usize,
    depth: usize,
}

fn lower(
    body: &[Statement],
    code: &mut Vec<(SourceSpan, Step)>,
    depth: usize,
    target: Option<Target>,
    patches: &mut Vec<(usize, usize)>,
) {
    for s in body {
        let at = s.site;

        let op = match &s.action {
            Action::Set(dst, expr) => Step::Set(*dst, expr.clone()),
            Action::Block { result, body } => {
                let base = patches.len();

                lower(body, code, depth, Some(Target { slot: *result, depth }), patches);

                if patches.len() > base && patches.last() == Some(&(code.len() - 1, 0)) {
                    patches.pop();
                    code.pop();
                }

                for (pc, unwind) in patches.drain(base..) {
                    code[pc].1 = if unwind == 0 {
                        Step::Jump(code.len())
                    } else {
                        Step::Leave(code.len(), unwind)
                    };
                }

                continue;
            }
            Action::Yield(value) => {
                let exit = target.expect("checked block boundary");

                code.push((at, Step::Set(exit.slot, Operation::Copy(*value))));
                patches.push((code.len(), depth - exit.depth));

                Step::Jump(0)
            }
            Action::Return(slot) => Step::Return(*slot),
            Action::Assert(slot, proof) => Step::Assert(*slot, *proof),
            Action::If { test, yes, no } => {
                let i = code.len();

                code.push((at, Step::Unless(*test, 0)));
                lower(yes, code, depth, target, patches);

                let j = code.len();

                code.push((at, Step::Jump(0)));
                code[i].1 = Step::Unless(*test, j + 1);
                lower(no, code, depth, target, patches);
                code[j].1 = Step::Jump(code.len());
                continue;
            }
            Action::For { item, source, end, inclusive, body } => {
                let i = code.len();

                code.push((at, Step::Jump(0)));
                lower(body, code, depth + 1, target, patches);
                code.push((at, Step::Advance(i)));

                code[i].1 = Step::Iterate {
                    item: *item,
                    source: *source,
                    end: *end,
                    inclusive: *inclusive,
                    exit: code.len(),
                };

                continue;
            }
        };

        code.push((at, op))
    }
}
