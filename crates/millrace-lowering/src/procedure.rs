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

            lower(&f.body, &mut steps, 0, &mut Vec::new());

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
    pending: usize,
}

fn lower(body: &[Statement], code: &mut Vec<(SourceSpan, Step)>, depth: usize, targets: &mut Vec<Target>) {
    for s in body {
        let at = s.site;

        let op = match &s.action {
            Action::Set(dst, expr) => Step::Set(*dst, expr.clone()),
            Action::Block { result, body } => {
                // Thread pending forward branches through their own
                // instruction slots. Only lexical depth consumes scratch.
                targets.push(Target { slot: *result, depth, pending: usize::MAX });
                lower(body, code, depth, targets);

                let mut pc = targets.pop().unwrap().pending;

                while pc != usize::MAX {
                    let Step::Leave(previous, unwind) = code[pc].1 else {
                        unreachable!()
                    };

                    if pc + 1 == code.len() && unwind == 0 {
                        code.pop();
                    } else {
                        code[pc].1 = if unwind == 0 {
                            Step::Jump(code.len())
                        } else {
                            Step::Leave(code.len(), unwind)
                        };
                    }

                    pc = previous;
                }

                continue;
            }
            Action::Yield(value, distance) => {
                let exit = targets.iter_mut().rev().nth(*distance).expect("checked block boundary");

                code.push((at, Step::Set(exit.slot, Operation::Copy(*value))));

                let link = std::mem::replace(&mut exit.pending, code.len());

                Step::Leave(link, depth - exit.depth)
            }
            Action::Return(slot) => Step::Return(*slot),
            Action::Information(_) => unreachable!("checked information obligations"),
            Action::Assert(slot, proof) => Step::Assert(*slot, *proof),
            Action::If { test, yes, no } => {
                let i = code.len();

                code.push((at, Step::Unless(*test, 0)));
                lower(yes, code, depth, targets);

                let j = code.len();

                code.push((at, Step::Jump(0)));
                code[i].1 = Step::Unless(*test, j + 1);
                lower(no, code, depth, targets);
                code[j].1 = Step::Jump(code.len());
                continue;
            }
            Action::While { test, prefix, body } => {
                let head = code.len();

                let (condition, iteration) = body.split_at(*prefix);

                lower(condition, code, depth, targets);

                let branch = code.len();

                code.push((at, Step::Jump(0)));

                // This cycle owns no VM counter. Yields unwind only counted loops.
                lower(iteration, code, depth, targets);
                code.push((at, Step::Resume(head)));
                code[branch].1 = Step::While { head, test: *test, exit: code.len() };

                continue;
            }
            Action::For { item, source, end, inclusive, body } => {
                let i = code.len();

                code.push((at, Step::Jump(0)));
                lower(body, code, depth + 1, targets);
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

/// Use the same addressed stream for standalone models and event activations.
pub fn draw_port(
    id: &str,
    shared: bool,
    input: &millrace_model_ir::economy::Innovation,
) -> millrace_execution_ir::dynamics::DrawPort {
    use sha2::{Digest, Sha256};

    let hash = Sha256::new()
        .chain_update(id.as_bytes())
        .chain_update([0])
        .chain_update(input.name.as_bytes())
        .finalize();

    millrace_execution_ir::dynamics::DrawPort {
        port: input.port,
        site: u64::from_le_bytes(hash[..8].try_into().unwrap()),
        shared,
        primitive: input.primitive,
    }
}

pub fn model_draws(graph: &millrace_model_ir::Computation) -> Vec<millrace_execution_ir::dynamics::DrawPort> {
    let mut draws = vec![];

    for sample in &graph.samples {
        if let millrace_model_ir::economy::SampleTransform::Function { inputs, .. } = &sample.transform {
            let id = sample.shared.as_ref().unwrap_or(&sample.name);

            draws.extend(inputs.iter().map(|input| draw_port(id, sample.shared.is_some(), input)));
        }
    }

    draws.sort_unstable_by_key(|d| d.port);

    draws
}
