//! Translate semantic evidence only after a client has selected its locale.
use millrace_diagnostics::{
    BindingError, CompileError, ConstraintError, InputSite, ObservationError, PremiseError, SemanticError,
};
use millrace_expression_ir::{BinaryOperator, Comparison, OperandIr};
use millrace_numerics::ArithmeticError;
use millrace_symbols::{AssumptionRef, InputDomainError, NumberDomain, ScalarValue, Unit, ValueType};

use crate::catalogue::{Locale, Message};

pub fn render_compile(error: &CompileError, locale: Locale) -> String {
    match *error {
        CompileError::Observation { root, reason } => locale.text(Message::BadObservation {
            root: &root.0.to_string(),
            reason: &observation(reason, locale),
        }),
        CompileError::EmptyOutputs => locale.text(Message::EmptyOutputs),
        CompileError::DuplicateOutput(root) => locale.text(Message::DuplicateOutput { root: &root.0.to_string() }),
        CompileError::UnknownRoot(root) => locale.text(Message::UnknownRoot { root: &root.0.to_string() }),
        CompileError::UndefinedOutput { root, expression, reason } => locale.text(Message::UndefinedOutput {
            root: &root.0.to_string(),
            expression: &expression.0.to_string(),
            reason: &arithmetic(reason, locale),
        }),
        CompileError::UnknownExpression { root, expression } => locale.text(Message::UnknownExpression {
            root: &root.0.to_string(),
            expression: &expression.0.to_string(),
        }),
        CompileError::Cycle(expression) => {
            locale.text(Message::CyclicExpression { expression: &expression.0.to_string() })
        }
        CompileError::UnboundInput { root, site, input } => locale.text(Message::UnboundInput {
            root: &root.0.to_string(),
            site: &input_site(site, locale),
            input: &input.0.to_string(),
        }),
        CompileError::InvalidPremise { root, site, input, reference, reason } => locale.text(Message::PremiseUse {
            root: &root.0.to_string(),
            site: &input_site(site, locale),
            input: &input.0.to_string(),
            id: &reference.id.0.to_string(),
            revision: &reference.revision.to_string(),
            reason: &render_premise(&reason, locale),
        }),
        CompileError::Constraint { root, reference, reason } => locale.text(Message::ConstraintUse {
            root: &root.0.to_string(),
            id: &reference.id.0.to_string(),
            revision: &reference.revision.to_string(),
            reason: &render_constraint(&reason, locale),
        }),
        CompileError::ConflictingColumn { column, first, second } => locale.text(Message::ColumnConflict {
            column: &column.0.to_string(),
            first: &first.0.to_string(),
            second: &second.0.to_string(),
        }),
        CompileError::Unsupported { root, expression, id, version } => locale.text(Message::UnsupportedOperation {
            root: &root.0.to_string(),
            expression: &expression.0.to_string(),
            id: &id.0.to_string(),
            version: &version.to_string(),
        }),
        CompileError::Invalid { root, expression, reason } => locale.text(Message::ValidationFailed {
            root: &root.0.to_string(),
            expression: &expression.0.to_string(),
            reason: &semantic(reason, locale),
        }),
        CompileError::InvalidBinding { root, site, input, assumption: None, reason } => {
            locale.text(Message::InvalidDirectBinding {
                root: &root.0.to_string(),
                site: &input_site(site, locale),
                input: &input.0.to_string(),
                reason: &binding(reason, locale),
            })
        }
        CompileError::InvalidBinding {
            root,
            site,
            input,
            assumption: Some(reference),
            reason,
        } => locale.text(Message::InvalidPremiseBinding {
            root: &root.0.to_string(),
            site: &input_site(site, locale),
            input: &input.0.to_string(),
            reference: &reference_id(reference),
            reason: &binding(reason, locale),
        }),
    }
}

pub fn render_premise(error: &PremiseError, locale: Locale) -> String {
    match *error {
        PremiseError::Missing => locale.text(Message::PremiseMissing),
        PremiseError::Stale { available } => locale.text(Message::PremiseStale { available: &available.to_string() }),
        PremiseError::ExpectedBinding => locale.text(Message::ExpectedBinding),
        PremiseError::ExpectedConstraint => locale.text(Message::ExpectedConstraint),
    }
}

pub fn render_constraint(error: &ConstraintError, locale: Locale) -> String {
    match *error {
        ConstraintError::Premise(error) => render_premise(&error, locale),
        ConstraintError::InvalidGuard(operand, ty) => locale.text(Message::GuardBoolean {
            operand: &operand_name(operand, locale),
            ty: &value_type(ty),
        }),
        ConstraintError::ExpectedBoolean(operand, ty) => locale.text(Message::PredicateBoolean {
            operand: &operand_name(operand, locale),
            ty: &value_type(ty),
        }),
        ConstraintError::IncompatibleOperands {
            left: ValueType::Boolean,
            right: ValueType::Boolean,
        } => locale.text(Message::BooleanEquality),
        ConstraintError::IncompatibleOperands { left, right } => {
            locale.text(Message::SameType { left: &value_type(left), right: &value_type(right) })
        }
        ConstraintError::Conflict { operand, other_root, other } => locale.text(Message::BoundConflict {
            operand: &operand_name(operand, locale),
            other: &reference_id(other),
            other_root: &other_root.0.to_string(),
        }),
        ConstraintError::ImpossibleComparison => locale.text(Message::ImpossibleComparison),
        ConstraintError::Violation { left, op, right } => locale.text(Message::FailedComparison {
            left: &scalar(left),
            op: comparison(op),
            right: &scalar(right),
        }),
        ConstraintError::Undefined { expression, reason } => locale.text(Message::UndefinedComparison {
            expression: &expression.0.to_string(),
            reason: &arithmetic(reason, locale),
        }),
        ConstraintError::UnprovenRequirement => locale.text(Message::ProofRequired),
    }
}

fn semantic(error: SemanticError, locale: Locale) -> String {
    match error {
        SemanticError::InvalidGuard(operand, ty) => locale.text(Message::GuardBoolean {
            operand: &operand_name(operand, locale),
            ty: &value_type(ty),
        }),
        SemanticError::BranchTypes(left, right) => {
            locale.text(Message::BranchTypes { left: &value_type(left), right: &value_type(right) })
        }
        SemanticError::InvalidFloor(ty) => locale.text(Message::InvalidFloor { ty: &value_type(ty) }),
        SemanticError::InvalidZero(ty) => locale.text(Message::InvalidZero { ty: &value_type(ty.into()) }),
        SemanticError::TypeMismatch { op, left: (a, left), right: (b, right) } => locale.text(Message::InvalidBinary {
            op: operator(op),
            a: &operand_name(a, locale),
            left: &value_type(left),
            b: &operand_name(b, locale),
            right: &value_type(right),
        }),
    }
}

fn observation(error: ObservationError, locale: Locale) -> String {
    match error {
        ObservationError::MixedRoots => locale.text(Message::MixedRoots),
        ObservationError::InvalidTrigger(inbox) => locale.text(Message::InvalidTrigger { inbox: &inbox.0.to_string() }),
        ObservationError::WrongReader(reader) => locale.text(Message::WrongReader { reader: &reader.0.to_string() }),
        ObservationError::InvalidBalance { input, account } => locale.text(Message::InvalidBalance {
            input: &input.0.to_string(),
            account: &account.0.to_string(),
        }),
        ObservationError::MissingOrigin(input) => locale.text(Message::MissingOrigin { input: &input.0.to_string() }),
        ObservationError::InvalidDestination(input) => {
            locale.text(Message::InvalidDestination { input: &input.0.to_string() })
        }
        ObservationError::AliasedColumn(column) => {
            locale.text(Message::AliasedColumn { column: &column.0.to_string() })
        }
        ObservationError::WrongUnit { input, expected, actual } => locale.text(Message::WrongUnit {
            input: &input.0.to_string(),
            expected: &value_type(expected),
            actual: &value_type(actual),
        }),
    }
}

fn binding(error: BindingError, locale: Locale) -> String {
    locale.text(match error {
        BindingError::AccessDenied => Message::BindingDenied,
        BindingError::InvalidValue(reason) => match reason {
            InputDomainError::WrongType => Message::WrongType,
            InputDomainError::NonPositiveDenominator => Message::Denominator,
            InputDomainError::InvalidLotSize => Message::InvalidLotSize,
            InputDomainError::NonPositivePrice => Message::NonPositivePrice,
        },
    })
}

fn arithmetic(error: ArithmeticError, locale: Locale) -> String {
    locale.text(match error {
        ArithmeticError::DivisionByZero => Message::DivisionByZero,
        ArithmeticError::NonPositiveDenominator => Message::Denominator,
        ArithmeticError::Overflow => Message::Overflow,
    })
}

fn input_site(site: InputSite, locale: Locale) -> String {
    match site {
        InputSite::Expression(id) => operand_name(OperandIr::Expression(id), locale),
        InputSite::Constraint(reference) => locale.text(Message::ConstraintSite { id: &reference_id(reference) }),
    }
}

fn reference_id(reference: AssumptionRef) -> String {
    format!("{}@{}", reference.id.0, reference.revision)
}

fn operand_name(operand: OperandIr, locale: Locale) -> String {
    match operand {
        OperandIr::Expression(id) => locale.text(Message::ExpressionSite { id: &id.0.to_string() }),
        OperandIr::Input(id) => locale.text(Message::InputSite { id: &id.0.to_string() }),
    }
}

fn comparison(op: Comparison) -> &'static str {
    match op {
        Comparison::Equal => "==",
        Comparison::Less => "<",
        Comparison::AtMost => "<=",
        Comparison::Greater => ">",
        Comparison::AtLeast => ">=",
    }
}

fn operator(op: BinaryOperator) -> &'static str {
    match op {
        BinaryOperator::Add => "+",
        BinaryOperator::Subtract => "-",
        BinaryOperator::Multiply => "*",
        BinaryOperator::Divide => "/",
        BinaryOperator::Max => "max",
        BinaryOperator::Greater => ">",
    }
}

fn scalar(value: ScalarValue) -> String {
    match value {
        ScalarValue::Integer(n) => n.to_string(),
        ScalarValue::Boolean(value) => value.to_string(),
        ScalarValue::Ratio { numerator, denominator } => format!("{numerator}/{denominator}"),
    }
}

// Type names and unit identities are language notation, independent of the UI language.
fn value_type(ty: ValueType) -> String {
    let ValueType::Quantity(quantity) = ty else {
        return "bool".into();
    };

    let domain = match quantity.domain {
        NumberDomain::Integer => "int",
        NumberDomain::Rational => "rational",
    };

    let unit = match quantity.unit {
        Unit::Scalar => return domain.into(),
        Unit::Money(currency) => format!("{currency:?}"),
        Unit::Price(currency, id) => format!("{currency:?}/share#{}", id.0),
        Unit::SharesPerLot(id) => format!("share#{0}/lot#{0}", id.0),
        Unit::CostPerLot(currency, id) => format!("{currency:?}/lot#{}", id.0),
        Unit::Lots(id) => format!("lot#{}", id.0),
        Unit::Shares(id) => format!("share#{}", id.0),
    };

    format!("{domain}[{unit}]")
}
