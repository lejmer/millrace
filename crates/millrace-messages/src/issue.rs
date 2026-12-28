use millrace_diagnostics::{DiagnosticCode, ExpectedSyntax, Issue, IssueDetail, IssueKind};

use crate::catalogue::{Locale, Message};
use crate::render_compile;

pub fn render(issue: &Issue, locale: Locale) -> String {
    let title = || locale.text(title(issue.kind));

    let detail = match issue.detail() {
        IssueDetail::Physical { record, column } => locale.text(Message::PhysicalLocation {
            record: &record.to_string(),
            column: &column.to_string(),
        }),
        IssueDetail::DataRow { row } => locale.text(Message::DataLocation { row: &row.to_string() }),
        IssueDetail::Period { start, period } => {
            format!("{} · {start} + n × {period} − 1", locale.label(crate::Label::PeriodBoundary))
        }
        IssueDetail::Tolerance => {
            return format!("{} · --tolerance output=5%,18.25", locale.label(crate::Label::ToleranceHelp));
        }
        IssueDetail::None => return title(),
        IssueDetail::Token(token) => {
            return match issue.kind {
                IssueKind::Expected => locale.text(Message::ExpectedToken { token }),
                IssueKind::Unexpected => locale.text(Message::UnexpectedToken { token }),
                _ => locale.text(Message::WithDetail { title: &title(), detail: token }),
            };
        }
        IssueDetail::Source(text) => return locale.text(Message::WithDetail { title: &title(), detail: text }),
        IssueDetail::Compile(error) => render_compile(error, locale),
        IssueDetail::Rank { rows, columns, rank } => locale.text(Message::RankEvidence {
            rows: &rows.to_string(),
            columns: &columns.to_string(),
            rank: &rank.to_string(),
        }),
    };

    locale.text(Message::WithDetail { title: &title(), detail: &detail })
}

fn title(kind: IssueKind) -> Message<'static> {
    match kind {
        IssueKind::ExpectedSyntax(syntax) => match syntax {
            ExpectedSyntax::Declaration => Message::ExpectedDeclaration,
            ExpectedSyntax::DurationUnit => Message::ExpectedDurationUnit,
            ExpectedSyntax::Effect => Message::ExpectedEffect,
            ExpectedSyntax::Expression => Message::ExpectedExpression,
            ExpectedSyntax::Assignment => Message::ExpectedAssignment,
            ExpectedSyntax::Obligation => Message::ExpectedObligation,
            ExpectedSyntax::Field => Message::ExpectedField,
            ExpectedSyntax::MetadataLiteral => Message::ExpectedMetadataLiteral,
            ExpectedSyntax::Identifier => Message::ExpectedIdentifier,
            ExpectedSyntax::Integer => Message::ExpectedInteger,
            ExpectedSyntax::Decimal => Message::ExpectedDecimal,
            ExpectedSyntax::String => Message::ExpectedString,
            ExpectedSyntax::Space => Message::ExpectedSpace,
            ExpectedSyntax::Comment => Message::ExpectedComment,
            ExpectedSyntax::EndOfInput => Message::ExpectedEndOfInput,
            ExpectedSyntax::InvalidToken => Message::ExpectedInvalidToken,
        },
        IssueKind::InvalidToken => Message::InvalidToken,
        IssueKind::Expected => Message::Expected,
        IssueKind::Unexpected => Message::Unexpected,
        IssueKind::DepthLimit => Message::DepthLimit,
        IssueKind::Duplicate => Message::Duplicate,
        IssueKind::Unknown => Message::Unknown,
        IssueKind::Cycle => Message::Cycle,
        IssueKind::TypeMismatch => Message::TypeMismatch,
        IssueKind::Missing => Message::Missing,
        IssueKind::Unsupported => Message::Unsupported,
        IssueKind::Domain => Message::Domain,
        IssueKind::Contract => Message::Contract,
        IssueKind::Ambiguous => Message::Ambiguous,
        IssueKind::Inaccessible => Message::Inaccessible,
        IssueKind::InvalidCall => Message::InvalidCall,
        IssueKind::ResourceLimit => Message::ResourceLimit,
        IssueKind::RankLoss => Message::RankLoss,
        IssueKind::ApproximateKey => Message::ApproximateKey,
        IssueKind::Solver => Message::Solver,
        IssueKind::MissingInterpretation => Message::MissingInterpretation,
        IssueKind::KernelUnsupported => Message::KernelUnsupported,
        IssueKind::UnsafeDerivative => Message::UnsafeDerivative,
        IssueKind::NumericalBudget => Message::NumericalBudget,
        IssueKind::NumericalSettings => Message::NumericalSettings,
        IssueKind::NumericalResolution => Message::NumericalResolution,
        IssueKind::RootBracket => Message::RootBracket,
        IssueKind::InvalidUnitPower => Message::InvalidUnitPower,
        IssueKind::LiteralScale => Message::LiteralScale,
        IssueKind::SampledParameter => Message::SampledParameter,
        IssueKind::MissingConsumer => Message::MissingConsumer,
        IssueKind::InputChanged => Message::InputChanged,
        IssueKind::MalformedRecord => Message::MalformedRecord,
        IssueKind::InvalidObservation => Message::InvalidObservation,
        IssueKind::Dynamics(fault, _) => {
            use millrace_diagnostics::dynamics::Fault;

            match fault {
                Fault::Missing => Message::DynamicsMissing,
                Fault::Duplicate => Message::DynamicsDuplicate,
                Fault::Access => Message::DynamicsAccess,
                Fault::Type => Message::DynamicsType,
                Fault::InvalidTime => Message::DynamicsInvalidTime,
                Fault::Calendar => Message::DynamicsCalendar,
                Fault::Conflict => Message::DynamicsConflict,
                Fault::Balance => Message::DynamicsBalance,
                Fault::Invariant => Message::DynamicsInvariant,
                Fault::Exhausted => Message::DynamicsExhausted,
                Fault::Feedback => Message::DynamicsFeedback,
                Fault::Incompatible => Message::DynamicsIncompatible,
                Fault::Unresolved => Message::DynamicsUnresolved,
                Fault::Ordering => Message::DynamicsOrdering,
                Fault::Numerical => Message::DynamicsNumerical,
                Fault::Checkpoint => Message::DynamicsCheckpoint,
                Fault::ArchiveRetention => Message::DynamicsArchiveRetention,
                Fault::TradeArchive => Message::DynamicsTradeArchive,
                Fault::Revision => Message::DynamicsRevision,
                Fault::Late => Message::DynamicsLate,
                Fault::Cancellation => Message::DynamicsCancellation,
                Fault::Kernel => Message::DynamicsKernel,
                Fault::Provider => Message::DynamicsProvider,
                Fault::Instrument => Message::DynamicsInstrument,
                Fault::PriceSource => Message::DynamicsPriceSource,
                Fault::ContractState => Message::DynamicsContractState,
                Fault::Quote => Message::DynamicsQuote,
                Fault::NoSolution => Message::DynamicsNoSolution,
                Fault::MultipleSolutions => Message::DynamicsMultipleSolutions,
                Fault::SolverBudget => Message::DynamicsSolverBudget,
                Fault::RowDimension => Message::DynamicsRowDimension,
            }
        }
        IssueKind::Existing(code) => existing(code),
    }
}

fn existing(code: DiagnosticCode) -> Message<'static> {
    match code {
        DiagnosticCode::InvalidSelection => Message::InvalidSelection,
        DiagnosticCode::InvalidExperiment => Message::InvalidExperiment,
        DiagnosticCode::InvalidPremise => Message::InvalidPremise,
        DiagnosticCode::InvalidConstraint => Message::InvalidConstraint,
        DiagnosticCode::UnprovenRequirement => Message::UnprovenRequirement,
        DiagnosticCode::RequirementViolated | DiagnosticCode::RuntimeRequirementViolated => {
            Message::RequirementViolated
        }
        DiagnosticCode::UndefinedRequirement => Message::UndefinedRequirement,
        DiagnosticCode::ConflictingRequirements => Message::ConflictingRequirements,
        DiagnosticCode::InvalidBatch => Message::InvalidBatch,
        DiagnosticCode::InvalidInput => Message::InvalidInput,
        DiagnosticCode::ArithmeticFailure => Message::ArithmeticFailure,
        DiagnosticCode::NoDependencyPath => Message::NoDependencyPath,
        DiagnosticCode::CancelledDependency => Message::CancelledDependency,
        DiagnosticCode::OpenThreshold => Message::OpenThreshold,
        DiagnosticCode::OpenSupportSearch => Message::OpenSupportSearch,
        DiagnosticCode::InvalidSupportCursor => Message::InvalidSupportCursor,
    }
}
