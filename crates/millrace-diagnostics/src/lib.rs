//! Stable semantic diagnostics shared by the analysis passes.

mod diagnostic;
mod ledger;
mod location;
mod outcome;
mod schedule;
pub use location::{DiagnosticSite, SourceMap};
pub use millrace_source::{SourceFile, SourceRevision, SourceSpan};

pub use diagnostic::{
    BindingError, CompileError, ConstraintError, InputSite, ObservationError, PremiseError,
    SemanticError,
};
pub use ledger::LedgerError;
pub use outcome::{Diagnostic, DiagnosticCode, DiagnosticOutcome};
pub use schedule::ScheduleError;
mod bag;
pub use bag::{DiagnosticBag, ExpectedSyntax, Issue, IssueKind};
