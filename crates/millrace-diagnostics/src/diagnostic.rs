use std::error::Error;
use std::fmt;

use millrace_core::{AssumptionId, ColumnId, ExpressionId, InputId, OperationId, RootId};
use millrace_expression_ir::{BinaryOperator, OperandIr};
use millrace_symbols::{AssumptionRef, InputDomainError, QuantityType, ValueType};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BindingError {
    AccessDenied,
    InvalidValue(InputDomainError),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SemanticError {
    InvalidGuard(OperandIr, ValueType),
    BranchTypes(ValueType, ValueType),
    InvalidFloor(ValueType),
    InvalidZero(QuantityType),
    TypeMismatch {
        op: BinaryOperator,
        left: (OperandIr, ValueType),
        right: (OperandIr, ValueType),
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompileError {
    Observation {
        root: RootId,
        reason: ObservationError,
    },
    EmptyOutputs,
    DuplicateOutput(RootId),
    UnknownRoot(RootId),
    UnknownExpression {
        root: RootId,
        expression: ExpressionId,
    },
    Cycle(ExpressionId),
    UnboundInput {
        root: RootId,
        expression: ExpressionId,
        input: InputId,
    },
    UnknownAssumption {
        root: RootId,
        expression: ExpressionId,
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
        expression: ExpressionId,
        id: OperationId,
        version: u32,
    },
    InvalidBinding {
        root: RootId,
        expression: ExpressionId,
        input: InputId,
        assumption: Option<AssumptionRef>,
        reason: BindingError,
    },
    Invalid {
        root: RootId,
        expression: ExpressionId,
        reason: SemanticError,
    },
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Observation { root, reason } => {
                write!(f, "{root:?} has invalid observation {reason:?}")
            }
            Self::EmptyOutputs => f.write_str("select at least one result"),
            Self::DuplicateOutput(root) => write!(f, "duplicate output {root:?}"),
            Self::UnknownRoot(root) => write!(f, "unknown result {root:?}"),
            Self::UnknownExpression { root, expression } => {
                write!(f, "{root:?} references unknown {expression:?}")
            }
            Self::Cycle(id) => write!(f, "cyclic dependency at {id:?}"),
            Self::UnboundInput {
                root,
                expression,
                input,
            } => {
                write!(f, "{root:?} at {expression:?} references unbound {input:?}")
            }
            Self::UnknownAssumption {
                root,
                expression,
                input,
                id,
            } => {
                write!(
                    f,
                    "{root:?} at {expression:?} input {input:?} references unknown {id:?}"
                )
            }
            Self::ConflictingColumn {
                column,
                first,
                second,
            } => write!(
                f,
                "{column:?} has conflicting declarations {first:?} and {second:?}"
            ),
            Self::Unsupported {
                root,
                expression,
                id,
                version,
            } => {
                write!(
                    f,
                    "{root:?} at {expression:?} uses unsupported {id:?} version {version}"
                )
            }
            Self::Invalid {
                root,
                expression,
                reason,
            } => write!(
                f,
                "{root:?} at {expression:?} failed validation with {reason:?}"
            ),
            Self::InvalidBinding {
                root,
                input,
                assumption,
                expression,
                reason,
            } => {
                write!(f, "{root:?} at {expression:?} reading {input:?}")?;
                if let Some(reference) = assumption {
                    write!(f, " using {reference:?}")?;
                }
                write!(f, " failed validation with {reason:?}")
            }
        }
    }
}

impl Error for CompileError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationError {
    MixedRoots,
    InvalidTrigger(millrace_core::InboxId),
    WrongReader(millrace_core::InstanceId),
    InvalidBalance {
        input: InputId,
        account: millrace_core::AccountId,
    },
    MissingOrigin(InputId),
    InvalidDestination(InputId),
    AliasedColumn(ColumnId),
    WrongUnit {
        input: InputId,
        expected: ValueType,
        actual: ValueType,
    },
}
