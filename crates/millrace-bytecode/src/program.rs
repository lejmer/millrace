use millrace_execution_ir::{ExecutionPlan, PlanStepId};

use crate::{BytecodeConstants, BytecodeInstruction, BytecodeOutputSlot, BytecodeRegisters};

/// One record per instruction. Follow the step to its source expression
/// and operands, and the demanding output to the authored root. A shared
/// step can occur under more than one root or guard.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BytecodeSource {
    pub step: PlanStepId,
    pub demand: BytecodeOutputSlot,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BytecodeProgramError {
    SourceCount {
        instructions: usize,
        sources: usize,
    },
    MissingStep {
        instruction: usize,
        step: PlanStepId,
    },
    MissingOutput {
        instruction: usize,
        demand: BytecodeOutputSlot,
    },
}

/// Immutable representation tied to its source plan. The cold source
/// map is separate so scanning instructions need not load diagnostics.
/// Construction guarantees source lookup only. The verifier must still
/// check instructions, storage, branch scopes and per-lane initialisation.
#[derive(Debug)]
pub struct BytecodeProgram<'plan> {
    plan: &'plan ExecutionPlan,
    registers: BytecodeRegisters,
    constants: BytecodeConstants,
    instructions: Box<[BytecodeInstruction]>,
    sources: Box<[BytecodeSource]>,
}

impl<'plan> BytecodeProgram<'plan> {
    pub fn from_parts(
        plan: &'plan ExecutionPlan,
        registers: BytecodeRegisters,
        constants: BytecodeConstants,
        instructions: Box<[BytecodeInstruction]>,
        sources: Box<[BytecodeSource]>,
    ) -> Result<Self, BytecodeProgramError> {
        if sources.len() != instructions.len() {
            return Err(BytecodeProgramError::SourceCount {
                instructions: instructions.len(),
                sources: sources.len(),
            });
        }
        for (instruction, &BytecodeSource { step, demand }) in sources.iter().enumerate() {
            if step.index() >= plan.steps().len() {
                return Err(BytecodeProgramError::MissingStep { instruction, step });
            }
            if demand.0 as usize >= plan.outputs().len() {
                return Err(BytecodeProgramError::MissingOutput {
                    instruction,
                    demand,
                });
            }
        }
        Ok(Self {
            plan,
            registers,
            constants,
            instructions,
            sources,
        })
    }

    pub fn plan(&self) -> &'plan ExecutionPlan {
        self.plan
    }

    pub fn registers(&self) -> BytecodeRegisters {
        self.registers
    }

    pub fn constants(&self) -> &BytecodeConstants {
        &self.constants
    }

    pub fn instructions(&self) -> &[BytecodeInstruction] {
        &self.instructions
    }

    pub fn sources(&self) -> &[BytecodeSource] {
        &self.sources
    }

    /// Retained table payload. Excludes the borrowed plan, worker storage,
    /// inline fields and allocator metadata.
    pub fn allocated_bytes(&self) -> usize {
        size_of_val(self.instructions())
            + size_of_val(self.sources())
            + self.constants.allocated_bytes()
    }
}
