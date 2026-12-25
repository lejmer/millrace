use millrace_execution_ir::procedure::{Procedure, ProcedurePlan, Step};
use millrace_expression_ir::routine::{Action, Statement};
use millrace_source::SourceSpan;
use millrace_type_checker::routine::Checked;
pub fn lower_procedures(checked: Checked<'_>) -> ProcedurePlan {
    let ir = checked.routines();
    let routines = ir
        .entries
        .iter()
        .map(|f| {
            let mut steps = Vec::new();
            lower(&f.body, &mut steps);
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
fn lower(body: &[Statement], code: &mut Vec<(SourceSpan, Step)>) {
    for s in body {
        let at = s.site;
        let op = match &s.action {
            Action::Set(dst, expr) => Step::Set(*dst, expr.clone()),
            Action::Return(slot) => Step::Return(*slot),
            Action::Assert(slot, proof) => Step::Assert(*slot, *proof),
            Action::If { test, yes, no } => {
                let i = code.len();
                code.push((at, Step::Unless(*test, 0)));
                lower(yes, code);
                let j = code.len();
                code.push((at, Step::Jump(0)));
                code[i].1 = Step::Unless(*test, j + 1);
                lower(no, code);
                code[j].1 = Step::Jump(code.len());
                continue;
            }
            Action::For {
                item,
                source,
                end,
                inclusive,
                body,
            } => {
                let i = code.len();
                code.push((at, Step::Jump(0)));
                lower(body, code);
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
