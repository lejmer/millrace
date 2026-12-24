//! Exact, block-oriented execution of verified Millrace bytecode.

mod batch;
mod execute;
mod mask;
mod prepare;
mod register;
mod requirement;

use millrace_backend::{
    BatchInputs, BatchOutputs, EvalError, KernelWorker, PreparedProgram, ScratchLayout,
};
use millrace_bytecode_verifier::VerifiedBytecodeProgram;

use batch::Layout;
use mask::Masks;
use register::Registers;

/// The instruction budget bounds expansion of shared guarded expressions.
/// The caller separately sets the maximum block width through the target.
pub struct BytecodeBackend {
    pub instruction_limit: usize,
}

struct Program<'plan> {
    verified: VerifiedBytecodeProgram<'plan>,
    layout: Layout<'plan>,
    scratch: ScratchLayout,
    // Empty true and false arms jump directly to their closing marker.
    skip: Box<[usize]>,
}

impl PreparedProgram for Program<'_> {
    fn scratch_layout(&self) -> ScratchLayout {
        self.scratch
    }

    fn create_worker(&self) -> Box<dyn KernelWorker + '_> {
        let width = self.scratch.max_lanes.get();
        Box::new(Worker {
            program: self,
            registers: Registers::new(&self.layout, width),
            masks: Masks::new(width, self.verified.max_branch_depth()),
        })
    }
}

struct Worker<'p> {
    program: &'p Program<'p>,
    registers: Registers,
    masks: Masks,
}

impl KernelWorker for Worker<'_> {
    fn evaluate(
        &mut self,
        batch: BatchInputs<'_>,
        outputs: BatchOutputs<'_, '_>,
    ) -> Result<(), EvalError> {
        let layout = &self.program.layout;
        layout.check(batch, outputs, self.program.scratch.max_lanes.get())?;
        let (lanes, invalid) = layout.gather(batch, &mut self.registers);
        if lanes != 0 {
            self.execute(batch, lanes)?;
        }
        if let Some(error) = invalid {
            return Err(error);
        }
        layout.publish(&self.registers, outputs, lanes);
        Ok(())
    }
}
