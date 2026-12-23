use millrace_backend::{Backend, PrepareError, PreparedProgram, ScratchLayout, Target};
use millrace_bytecode::BytecodeInstruction;
use millrace_bytecode_emitter::{BytecodeEmissionError, emit_bytecode};
use millrace_bytecode_verifier::{VerifiedBytecodeProgram, verify_bytecode};
use millrace_execution_ir::ExecutionPlan;

use crate::batch::Layout;
use crate::mask::words;
use crate::{BytecodeBackend, Program};

impl Backend for BytecodeBackend {
    fn prepare<'p>(
        &self,
        plan: &'p ExecutionPlan,
        target: Target,
    ) -> Result<Box<dyn PreparedProgram + 'p>, PrepareError> {
        let raw = emit_bytecode(plan, self.instruction_limit).map_err(|error| match error {
            BytecodeEmissionError::InvalidInput(id) => PrepareError::InvalidInput(id),
            BytecodeEmissionError::DuplicateRoot(id) => PrepareError::DuplicateRoot(id),
            BytecodeEmissionError::InvalidSignature(source) => {
                PrepareError::UnsupportedStep(plan.steps()[source.step.index()].source)
            }
            BytecodeEmissionError::InstructionLimit { limit, source } => {
                PrepareError::InstructionLimit {
                    limit,
                    root: plan.outputs()[source.demand.0 as usize].root,
                    expression: plan.steps()[source.step.index()].source,
                }
            }
            BytecodeEmissionError::SlotOverflow => PrepareError::ProgramTooLarge,
            BytecodeEmissionError::SourceMap(_) => PrepareError::InvalidProgram,
        })?;
        let verified = verify_bytecode(raw).map_err(|_| PrepareError::InvalidProgram)?;
        let layout = Layout::new(plan, verified.program().registers())?;
        let bytes = payload(&layout, &verified, target).ok_or(PrepareError::ScratchTooLarge)?;
        let skip = skip_targets(&verified);
        Ok(Box::new(Program {
            verified,
            layout,
            scratch: ScratchLayout {
                max_lanes: target.max_lanes,
                bytes,
            },
            skip,
        }))
    }
}

fn payload(
    layout: &Layout,
    program: &VerifiedBytecodeProgram<'_>,
    target: Target,
) -> Option<usize> {
    let mask_bytes = words(target.max_lanes.get())
        .checked_mul(size_of::<u64>())?
        .checked_mul(program.max_branch_depth().checked_add(1)?)?;
    layout
        .banks
        .payload_bytes(target.max_lanes)?
        .checked_add(mask_bytes)
        .filter(|&bytes| bytes <= isize::MAX as usize)
}

// For each instruction, find the next marker at the same nesting level.
// This also lets a failed instruction skip a now-empty arm in constant time.
fn skip_targets(program: &VerifiedBytecodeProgram<'_>) -> Box<[usize]> {
    // Without a branch every nonempty prefix remains active. A fault
    // on lane zero exits immediately, so no skip can be requested.
    if program.max_branch_depth() == 0 {
        return Box::new([]);
    }
    let code = program.program().instructions();
    let mut stack = Vec::with_capacity(program.max_branch_depth());
    let mut skip = vec![code.len(); code.len()];
    let mut next = code.len();
    for (pc, op) in code.iter().enumerate().rev() {
        skip[pc] = next;
        match op {
            BytecodeInstruction::EndIf => {
                stack.push(next);
                next = pc;
            }
            BytecodeInstruction::Else => next = pc,
            BytecodeInstruction::BeginIf(_) => next = stack.pop().expect("verified scope"),
            _ => {}
        }
    }
    skip.into_boxed_slice()
}
