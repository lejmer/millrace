//! Static checks for the typed, guarded M1 bytecode format.

mod check;
mod cursor;
mod value;

use millrace_bytecode::{BytecodeProgram, BytecodeSource};
use millrace_core::{InputId, RootId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BytecodeVerificationError {
    InvalidInput(InputId),
    DuplicateRoot(RootId),
    Instruction {
        /// Zero-based index. Equal to the instruction count for a truncated program.
        instruction: usize,
        source: Option<BytecodeSource>,
        reason: BytecodeViolation,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BytecodeViolation {
    UnexpectedEnd,
    TrailingInstruction,
    WrongSource,
    WrongOperation,
    WrongDomain,
    WrongShape,
    WrongInput,
    WrongOutput,
    RegisterOutOfBounds,
    ConstantOutOfBounds,
    AliasedDestination,
    /// The required definition does not cover the current scope.
    InvalidRead,
    InvalidScope,
    IncompleteMerge,
}

impl std::fmt::Display for BytecodeVerificationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidInput(id) => write!(f, "invalid bytecode input {id:?}"),
            Self::DuplicateRoot(id) => write!(f, "duplicate output {id:?}"),
            Self::Instruction {
                instruction,
                source,
                reason,
            } => {
                write!(
                    f,
                    "bytecode instruction {instruction} failed verification ({reason:?})"
                )?;
                if let Some(source) = source {
                    write!(f, " at {source:?}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for BytecodeVerificationError {}

/// An immutable program checked against its borrowed, semantically typed plan.
/// Batch lengths, worker sizes and arithmetic failures remain runtime concerns.
#[derive(Debug)]
pub struct VerifiedBytecodeProgram<'plan> {
    program: BytecodeProgram<'plan>,
    max_branch_depth: usize,
}

impl<'plan> VerifiedBytecodeProgram<'plan> {
    pub fn program(&self) -> &BytecodeProgram<'plan> {
        &self.program
    }

    /// Maximum number of simultaneously open mask splits.
    pub fn max_branch_depth(&self) -> usize {
        self.max_branch_depth
    }
}

/// Check the M1 demand order, physical signatures, storage and definite writes.
/// No verifier state or per-lane bitmaps are retained by the result.
pub fn verify_bytecode(
    program: BytecodeProgram<'_>,
) -> Result<VerifiedBytecodeProgram<'_>, BytecodeVerificationError> {
    let max_branch_depth = check::verify(&program)?;
    Ok(VerifiedBytecodeProgram {
        program,
        max_branch_depth,
    })
}
pub mod procedure;
