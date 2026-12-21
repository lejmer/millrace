use std::error::Error;
use std::fmt;

use millrace_core::{AssumptionId, AssumptionRef, ColumnId, InputId, OperationId, RootId};
use millrace_plan::PlanError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompileError {
    EmptyOutputs,
    DuplicateOutput(RootId),
    UnknownRoot(RootId),
    Cycle(RootId),
    UnboundInput {
        root: RootId,
        input: InputId,
    },
    UnknownAssumption {
        root: RootId,
        input: InputId,
        id: AssumptionId,
    },
    ConflictingColumn {
        column: ColumnId,
        first: InputId,
        second: InputId,
    },
    Unsupported {
        root: RootId,
        id: OperationId,
        version: u32,
    },
    Invalid {
        root: RootId,
        assumption: Option<AssumptionRef>,
        reason: PlanError,
    },
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyOutputs => f.write_str("select at least one result"),
            Self::DuplicateOutput(root) => write!(f, "duplicate output {root:?}"),
            Self::UnknownRoot(root) => write!(f, "unknown result {root:?}"),
            Self::Cycle(root) => write!(f, "cyclic dependency at {root:?}"),
            Self::UnboundInput { root, input } => {
                write!(f, "{root:?} references unbound {input:?}")
            }
            Self::UnknownAssumption { root, input, id } => {
                write!(f, "{root:?} input {input:?} references unknown {id:?}")
            }
            Self::ConflictingColumn {
                column,
                first,
                second,
            } => write!(
                f,
                "{column:?} has conflicting declarations {first:?} and {second:?}"
            ),
            Self::Unsupported { root, id, version } => {
                write!(f, "{root:?} uses unsupported {id:?} version {version}")
            }
            Self::Invalid {
                root,
                assumption,
                reason,
            } => {
                write!(f, "{root:?}")?;
                if let Some(reference) = assumption {
                    write!(f, " using {reference:?}")?;
                }
                write!(f, " failed validation with {reason:?}")
            }
        }
    }
}

impl Error for CompileError {}
