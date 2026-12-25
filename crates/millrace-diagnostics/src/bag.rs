use crate::{DiagnosticCode, DiagnosticOutcome, SourceSpan};
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub enum ExpectedSyntax {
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
    Solver,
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
            Self::Solver => "MR-B013",
            Self::Existing(c) => c.id(),
        }
    }

    pub fn outcome(self) -> DiagnosticOutcome {
        match self {
            Self::Existing(c) => c.outcome(),
            Self::RankLoss => DiagnosticOutcome::Warning,
            _ => DiagnosticOutcome::CompileTimeError,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct Issue {
    pub span: SourceSpan,
    pub kind: IssueKind,
    pub detail: Arc<str>,
    pub related: Arc<[SourceSpan]>,
    pub occurrence: u64,
}

impl Issue {
    pub fn new(span: SourceSpan, kind: IssueKind, detail: impl Into<Arc<str>>) -> Self {
        Self {
            span,
            kind,
            detail: detail.into(),
            related: Arc::default(),
            occurrence: 0,
        }
    }

    pub fn with_related(mut self, span: SourceSpan) -> Self {
        self.related = Arc::from([span]);

        self
    }
}

/// A query publishes a sorted immutable bag. Union shares the reports.
#[derive(Clone, Debug, Default)]
pub struct DiagnosticBag(Option<Arc<[Arc<Issue>]>>);

impl DiagnosticBag {
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Issue> {
        self.0.as_deref().unwrap_or(&[]).iter().map(AsRef::as_ref)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    pub fn has_errors(&self) -> bool {
        self.iter().any(|d| {
            matches!(
                d.kind.outcome(),
                DiagnosticOutcome::CompileTimeError | DiagnosticOutcome::RuntimeError
            )
        })
    }

    pub fn merge<'a>(bags: impl IntoIterator<Item = &'a Self>) -> Self {
        let all: BTreeSet<_> = bags
            .into_iter()
            .flat_map(|b| b.0.as_deref().unwrap_or(&[]).iter().cloned())
            .collect();

        if all.is_empty() {
            Self::default()
        } else {
            Self(Some(all.into_iter().collect()))
        }
    }
}

impl FromIterator<Issue> for DiagnosticBag {
    fn from_iter<I: IntoIterator<Item = Issue>>(issues: I) -> Self {
        let mut v: Vec<_> = issues.into_iter().collect();

        v.sort_unstable();
        v.dedup();

        if v.is_empty() {
            Self::default()
        } else {
            Self(Some(v.into_iter().map(Arc::new).collect()))
        }
    }
}
