use std::error::Error;
use std::fmt;

use millrace_core::{ColumnId, ExpressionId, InputId, OperationId, RootId};
use millrace_expression_ir::{BinaryOperator, Comparison, OperandIr};
use millrace_symbols::ScalarValue;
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
    UndefinedOutput {
        root: RootId,
        expression: ExpressionId,
        reason: millrace_numerics::ArithmeticError,
    },
    UnknownExpression {
        root: RootId,
        expression: ExpressionId,
    },
    Cycle(ExpressionId),
    UnboundInput {
        root: RootId,
        site: InputSite,
        input: InputId,
    },
    InvalidPremise {
        root: RootId,
        site: InputSite,
        input: InputId,
        reference: AssumptionRef,
        reason: PremiseError,
    },
    Constraint {
        root: RootId,
        reference: AssumptionRef,
        reason: ConstraintError,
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
        site: InputSite,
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
            Self::UndefinedOutput {
                root,
                expression,
                reason,
            } => {
                write!(
                    f,
                    "Output {} is undefined at expression {} ({reason:?})",
                    root.0, expression.0
                )
            }
            Self::UnknownExpression { root, expression } => {
                write!(f, "{root:?} references unknown {expression:?}")
            }
            Self::Cycle(id) => write!(f, "cyclic dependency at {id:?}"),
            Self::UnboundInput { root, site, input } => {
                write!(f, "{root:?} at {site:?} references unbound {input:?}")
            }
            Self::InvalidPremise {
                root,
                site,
                input,
                reference,
                reason,
            } => {
                write!(
                    f,
                    "Output {} at {site:?} reads input {} from premise {} at revision {}. {reason}",
                    root.0, input.0, reference.id.0, reference.revision
                )
            }
            Self::Constraint {
                root,
                reference,
                reason,
            } => write!(
                f,
                "Output {} uses constraint {} at revision {}. {reason}",
                root.0, reference.id.0, reference.revision
            ),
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
                site,
                reason,
            } => {
                write!(f, "{root:?} at {site:?} reading {input:?}")?;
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputSite {
    Expression(ExpressionId),
    Constraint(AssumptionRef),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PremiseError {
    Missing,
    Stale { available: u32 },
    ExpectedBinding,
    ExpectedConstraint,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConstraintError {
    Premise(PremiseError),
    InvalidGuard(OperandIr, ValueType),
    ExpectedBoolean(OperandIr, ValueType),
    IncompatibleOperands {
        left: ValueType,
        right: ValueType,
    },
    ImpossibleComparison,
    Conflict {
        operand: OperandIr,
        other_root: RootId,
        other: AssumptionRef,
    },
    Violation {
        left: ScalarValue,
        op: Comparison,
        right: ScalarValue,
    },
    Undefined {
        expression: ExpressionId,
        reason: millrace_numerics::ArithmeticError,
    },
    UnprovenRequirement,
}

impl crate::Diagnostic for CompileError {
    fn sites(&self) -> [Option<crate::DiagnosticSite>; 2] {
        crate::location::compile_sites(*self)
    }
    fn code(&self) -> crate::DiagnosticCode {
        use crate::DiagnosticCode;
        match self {
            Self::InvalidPremise { .. }
            | Self::Constraint {
                reason: ConstraintError::Premise(_),
                ..
            } => DiagnosticCode::InvalidPremise,
            Self::Constraint {
                reason: ConstraintError::UnprovenRequirement,
                ..
            } => DiagnosticCode::UnprovenRequirement,
            Self::Constraint {
                reason: ConstraintError::Violation { .. } | ConstraintError::ImpossibleComparison,
                ..
            } => DiagnosticCode::RequirementViolated,
            Self::Constraint {
                reason: ConstraintError::Conflict { .. },
                ..
            } => DiagnosticCode::ConflictingRequirements,
            Self::Constraint {
                reason: ConstraintError::Undefined { .. },
                ..
            }
            | Self::UndefinedOutput { .. } => DiagnosticCode::UndefinedRequirement,
            Self::Constraint { .. } => DiagnosticCode::InvalidConstraint,
            _ => DiagnosticCode::InvalidSelection,
        }
    }
}

impl fmt::Display for PremiseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("The selected catalogue has no declaration with this ID."),
            Self::Stale { available } => write!(
                f,
                "The catalogue contains revision {available}. Check the declaration before updating the reference."
            ),
            Self::ExpectedBinding => {
                f.write_str("This input needs a binding. The referenced premise is a constraint.")
            }
            Self::ExpectedConstraint => {
                f.write_str("This use needs a constraint. The referenced premise is a binding.")
            }
        }
    }
}

impl fmt::Display for ConstraintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Premise(error) => fmt::Display::fmt(error, f),
            Self::InvalidGuard(operand, ty) => {
                write!(f, "Guard {operand:?} must be Boolean. It has type {ty:?}.")
            }
            Self::ExpectedBoolean(operand, ty) => write!(
                f,
                "Predicate {operand:?} must be Boolean. It has type {ty:?}."
            ),
            Self::IncompatibleOperands {
                left: ValueType::Boolean,
                right: ValueType::Boolean,
            } => f.write_str("Boolean operands support equality only."),
            Self::IncompatibleOperands { left, right } => write!(
                f,
                "Comparison requires identical types. The operands have types {left:?} and {right:?}."
            ),
            Self::Conflict {
                operand,
                other_root,
                other,
            } => write!(
                f,
                "The bound on {operand:?} conflicts with {other:?} required by {other_root:?}."
            ),
            Self::ImpossibleComparison => f.write_str(
                "The comparison cannot hold for any value in the declared input domain.",
            ),
            Self::Violation { left, op, right } => {
                write!(f, "Required comparison failed ({left:?} {op:?} {right:?}).")
            }
            Self::Undefined { expression, reason } => write!(
                f,
                "Cannot evaluate {expression:?} in this requirement ({reason:?})."
            ),
            Self::UnprovenRequirement => f.write_str(
                "The required predicate has not been established. Execution is blocked.",
            ),
        }
    }
}
