use crate::{CompileError, Diagnostic, DiagnosticCode, DiagnosticOutcome, SourceSpan};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub enum ExpectedSyntax {
    Identifier,
    Integer,
    Decimal,
    String,
    Space,
    Comment,
    EndOfInput,
    InvalidToken,
    Declaration,
    DurationUnit,
    Effect,
    Expression,
    Assignment,
    Obligation,
    Field,
    MetadataLiteral,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub enum IssueKind {
    ExpectedSyntax(ExpectedSyntax),
    InvalidToken,
    Expected,
    Unexpected,
    DepthLimit,
    Duplicate,
    Unknown,
    Cycle,
    TypeMismatch,
    Missing,
    Unsupported,
    Domain,
    Contract,
    Ambiguous,
    Inaccessible,
    InvalidCall,
    ResourceLimit,
    RankLoss,
    ApproximateKey,
    Solver,
    MissingInterpretation,
    KernelUnsupported,
    UnsafeDerivative,
    NumericalBudget,
    NumericalSettings,
    NumericalResolution,
    RootBracket,
    InvalidUnitPower,
    LiteralScale,
    SampledParameter,
    MissingConsumer,
    InputChanged,
    MalformedRecord,
    InvalidObservation,
    Dynamics(crate::dynamics::Fault, bool),
    Existing(DiagnosticCode),
}

impl IssueKind {
    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidToken => "MR-S001",
            Self::Expected | Self::ExpectedSyntax(_) => "MR-S002",
            Self::Unexpected => "MR-S003",
            Self::DepthLimit => "MR-S004",
            Self::Duplicate => "MR-B001",
            Self::Unknown => "MR-B002",
            Self::Cycle => "MR-B003",
            Self::TypeMismatch => "MR-B004",
            Self::Missing => "MR-B005",
            Self::Unsupported => "MR-B006",
            Self::Domain => "MR-B007",
            Self::Contract => "MR-B008",
            Self::Ambiguous => "MR-B009",
            Self::Inaccessible => "MR-B010",
            Self::InvalidCall => "MR-B011",
            Self::ResourceLimit => "MR-B012",
            Self::RankLoss => "MR-W003",
            Self::ApproximateKey => "MR-W004",
            Self::Solver => "MR-B013",
            Self::MissingInterpretation => "MR-B018",
            Self::KernelUnsupported => "MR-N001",
            Self::UnsafeDerivative => "MR-N002",
            Self::NumericalBudget => "MR-N003",
            Self::NumericalSettings => "MR-N004",
            Self::NumericalResolution => "MR-N005",
            Self::RootBracket => "MR-N006",
            Self::InvalidUnitPower => "MR-B014",
            Self::LiteralScale => "MR-B015",
            Self::SampledParameter => "MR-B016",
            Self::MissingConsumer => "MR-B017",
            Self::InputChanged => "MR-D003",
            Self::MalformedRecord => "MR-D004",
            Self::InvalidObservation => "MR-D005",
            Self::Dynamics(_, true) => "MR-D002",
            Self::Dynamics(_, false) => "MR-D001",
            Self::Existing(c) => c.id(),
        }
    }

    pub fn outcome(self) -> DiagnosticOutcome {
        match self {
            Self::Existing(c) => c.outcome(),
            Self::RankLoss | Self::ApproximateKey => DiagnosticOutcome::Warning,
            Self::NumericalBudget
            | Self::NumericalResolution
            | Self::RootBracket
            | Self::NumericalSettings
            | Self::InputChanged
            | Self::MalformedRecord
            | Self::InvalidObservation
            | Self::Dynamics(_, true) => DiagnosticOutcome::RuntimeError,
            _ => DiagnosticOutcome::CompileTimeError,
        }
    }
}

/// Evidence is independent of the client locale. Source text is never interpreted as a template.
#[derive(Clone, Debug, Default, Eq, PartialEq, Hash)]
pub enum IssueDetail {
    #[default]
    None,
    Source(Arc<str>),
    Physical {
        record: usize,
        column: usize,
    },
    DataRow {
        row: usize,
    },
    Period {
        start: u64,
        period: u64,
    },
    Tolerance,
    Token(&'static str),
    Compile(Arc<CompileError>),
    Rank {
        rows: usize,
        columns: usize,
        rank: usize,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Issue {
    pub span: SourceSpan,
    pub kind: IssueKind,
    detail: IssueDetail,
    pub related: Arc<[SourceSpan]>,
    pub occurrence: u64,
}

impl Issue {
    pub fn new(span: SourceSpan, kind: IssueKind) -> Self {
        Self {
            span,
            kind,
            detail: IssueDetail::None,
            related: Arc::default(),
            occurrence: 0,
        }
    }

    /// Preserve a spelling from the source program or a client-supplied value.
    pub fn source(span: SourceSpan, kind: IssueKind, text: impl AsRef<str>) -> Self {
        let mut issue = Self::new(span, kind);

        if !text.as_ref().is_empty() {
            issue.detail = IssueDetail::Source(text.as_ref().into());
        }

        issue
    }

    pub fn token(span: SourceSpan, kind: IssueKind, spelling: &'static str) -> Self {
        Self {
            detail: IssueDetail::Token(spelling),
            ..Self::new(span, kind)
        }
    }

    pub fn malformed(span: SourceSpan, record: usize, column: usize) -> Self {
        Self {
            detail: IssueDetail::Physical { record, column },
            ..Self::new(span, IssueKind::MalformedRecord)
        }
    }

    pub fn observation(span: SourceSpan, row: usize) -> Self {
        Self {
            detail: IssueDetail::DataRow { row },
            ..Self::new(span, IssueKind::InvalidObservation)
        }
    }

    pub fn rank_loss(span: SourceSpan, (rows, columns): (usize, usize), rank: usize) -> Self {
        Self {
            detail: IssueDetail::Rank { rows, columns, rank },
            ..Self::new(span, IssueKind::RankLoss)
        }
    }

    pub fn period(span: SourceSpan, start: u64, period: u64) -> Self {
        Self {
            detail: IssueDetail::Period { start, period },
            ..Self::new(span, IssueKind::Dynamics(crate::dynamics::Fault::InvalidTime, false))
        }
    }

    pub fn tolerance(span: SourceSpan) -> Self {
        Self {
            detail: IssueDetail::Tolerance,
            ..Self::new(span, IssueKind::Dynamics(crate::dynamics::Fault::Incompatible, false))
        }
    }

    pub fn detail(&self) -> &IssueDetail {
        &self.detail
    }

    pub fn compile(span: SourceSpan, error: CompileError) -> Self {
        Self {
            detail: IssueDetail::Compile(Arc::new(error)),
            ..Self::new(span, IssueKind::Existing(error.code()))
        }
    }

    /// Reanchor a dependency failure without replacing its evidence or losing related sites.
    pub fn at_use(mut self, span: SourceSpan) -> Self {
        let origin = std::mem::replace(&mut self.span, span);

        self.related = std::iter::once(origin).chain(self.related.iter().copied()).collect();

        self
    }

    pub fn with_related(mut self, span: SourceSpan) -> Self {
        self.related = Arc::from([span]);

        self
    }
}
