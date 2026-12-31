use std::error::Error;
use std::fmt;

use millrace_core::{ColumnId, ExpressionId, InputId, OperationId, RootId};
use millrace_expression_ir::{BinaryOperator, Comparison, OperandIr};
use millrace_symbols::ScalarValue;
use millrace_symbols::{AssumptionRef, InputDomainError, QuantityType, ValueType};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum BindingError {
    AccessDenied,
    InvalidValue(InputDomainError),
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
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

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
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

/// Rust's Error trait requires Display. User-facing prose belongs to millrace-messages.
impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {self:?}", crate::Diagnostic::code(self).id())
    }
}

impl Error for CompileError {}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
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

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum InputSite {
    Expression(ExpressionId),
    Constraint(AssumptionRef),
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PremiseError {
    Missing,
    Stale {
        available: u64,
    },
    ExpectedBinding,
    ExpectedConstraint,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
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
            Self::InvalidPremise { .. } | Self::Constraint { reason: ConstraintError::Premise(_), .. } => {
                DiagnosticCode::InvalidPremise
            }
            Self::Constraint { reason: ConstraintError::UnprovenRequirement, .. } => {
                DiagnosticCode::UnprovenRequirement
            }
            Self::Constraint {
                reason: ConstraintError::Violation { .. } | ConstraintError::ImpossibleComparison,
                ..
            } => DiagnosticCode::RequirementViolated,
            Self::Constraint { reason: ConstraintError::Conflict { .. }, .. } => {
                DiagnosticCode::ConflictingRequirements
            }
            Self::Constraint { reason: ConstraintError::Undefined { .. }, .. } | Self::UndefinedOutput { .. } => {
                DiagnosticCode::UndefinedRequirement
            }
            Self::Constraint { .. } => DiagnosticCode::InvalidConstraint,
            _ => DiagnosticCode::InvalidSelection,
        }
    }
}
