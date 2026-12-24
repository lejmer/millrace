//! Stable semantic diagnostics shared by the analysis passes.

mod diagnostic;
mod ledger;
mod outcome;
mod schedule;

pub use diagnostic::{
    BindingError, CompileError, ConstraintError, InputSite, ObservationError, PremiseError,
    SemanticError,
};
pub use ledger::LedgerError;
pub use outcome::{Diagnostic, DiagnosticCode, DiagnosticOutcome};
pub use schedule::ScheduleError;
