//! Guarded scheduling, instruction selection and allocation for Millrace bytecode.

mod allocate;
mod bindings;
mod schedule;
mod select;

use millrace_bytecode::{BytecodeProgram, BytecodeProgramError, BytecodeSource};
use millrace_core::{InputId, RootId};
use millrace_execution_ir::ExecutionPlan;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BytecodeEmissionError {
    InvalidInput(InputId),
    DuplicateRoot(RootId),
    InvalidSignature(BytecodeSource),
    InstructionLimit {
        limit: usize,
        source: BytecodeSource,
    },
    SlotOverflow,
    SourceMap(BytecodeProgramError),
}

impl std::fmt::Display for BytecodeEmissionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidInput(input) => write!(f, "invalid bytecode input {input:?}"),
            Self::DuplicateRoot(root) => write!(f, "duplicate output {root:?}"),
            Self::InvalidSignature(source) => {
                write!(f, "unsupported physical signature at {source:?}")
            }
            Self::InstructionLimit { limit, source } => {
                write!(f, "instruction limit {limit} exceeded at {source:?}")
            }
            Self::SlotOverflow => f.write_str("bytecode slot exceeds the 32-bit range"),
            Self::SourceMap(reason) => write!(f, "invalid emitted source map {reason:?}"),
        }
    }
}

impl std::error::Error for BytecodeEmissionError {}

/// Emit an unverified program from a semantically checked execution plan.
/// Each instruction, including promotions, control markers and stores, counts
/// towards the caller's budget. No partial program escapes on failure.
///
/// The caller chooses the limit because a shared expression can require
/// separate evaluations in incomparable guard scopes.
pub fn emit_bytecode(
    plan: &ExecutionPlan,
    instruction_limit: usize,
) -> Result<BytecodeProgram<'_>, BytecodeEmissionError> {
    let bindings = bindings::Bindings::prepare(plan)?;
    let schedule = schedule::schedule_outputs(plan, bindings, instruction_limit)?;
    allocate::allocate_registers(plan, schedule)
}

fn slot(index: usize) -> Result<u32, BytecodeEmissionError> {
    index
        .try_into()
        .map_err(|_| BytecodeEmissionError::SlotOverflow)
}
pub mod procedure;
