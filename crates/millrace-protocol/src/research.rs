//! Versioned research projection. Only a trusted host can grant research
//! access. A participant projection must never include these records.
mod analysis;
mod derivation;
mod session;
pub use session::{ResearchCapture, ResearchEnvelope, ResearchSession};

use crate::{
    DecisionComparison, Observable,
    json::{scalar, separator},
};
use millrace_backend::EvalError;
use millrace_core::{InputId, RootId};
use millrace_diagnostics::{CompileError, ConstraintError, DiagnosticCode};
use millrace_expression_ir::Comparison;
use millrace_hypotheses::{DecisionCase, Observation, SupportAnalysis};
use millrace_symbolic_analysis::ThresholdDerivation;
use millrace_symbols::{AssumptionRef, ScalarValue};
use std::io::{self, Write};

pub const RESEARCH_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Audience {
    PrivilegedResearch,
    Participant,
}

#[derive(Clone, Copy, Debug)]
pub struct ResearchScope {
    pub audience: Audience,
    pub model_revision: u64,
    pub experiment: u64,
}

pub struct ResearchPair<'a, 'q, 'm> {
    pub analysis: &'a SupportAnalysis<'q, 'm>,
    pub comparison: &'a DecisionComparison,
    pub target: Observable,
    pub cases: [DecisionCase; 2],
    pub no_path: bool,
    pub cancelled: bool,
}

pub enum ResearchRecord<'a, 'q, 'm> {
    Rejected {
        error: CompileError,
        assignments: Vec<(InputId, ScalarValue)>,
    },
    Aborted {
        error: EvalError,
        assignments: Vec<(InputId, ScalarValue)>,
    },
    Open(&'a ThresholdDerivation<'q, 'm>),
    Observation(&'a SupportAnalysis<'q, 'm>, Observation),
    Pair(ResearchPair<'a, 'q, 'm>),
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "unsupported research evidence")
}

impl ResearchRecord<'_, '_, '_> {
    // Only the session can select the header and release this payload.
    fn write_json(&self, scope: ResearchScope, mut out: impl Write) -> io::Result<()> {
        if scope.audience != Audience::PrivilegedResearch {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "research evidence is private",
            ));
        }
        let (kind, code, outcome) = match self {
            Self::Rejected {
                error:
                    CompileError::Constraint {
                        reason: ConstraintError::Violation { .. },
                        ..
                    },
                ..
            } => (
                "rejected",
                DiagnosticCode::RequirementViolated.id(),
                "compile_error",
            ),
            Self::Aborted {
                error: EvalError::Requirement { .. },
                ..
            } => (
                "aborted",
                DiagnosticCode::RuntimeRequirementViolated.id(),
                "runtime_error",
            ),
            Self::Open(p) if !p.is_complete() => (
                "open",
                DiagnosticCode::OpenThreshold.id(),
                "open_obligation",
            ),
            Self::Observation(..) => ("observation", "", ""),
            Self::Pair(pair) if pair.cancelled => {
                ("pair", DiagnosticCode::CancelledDependency.id(), "warning")
            }
            Self::Pair(pair) if pair.no_path => {
                ("pair", DiagnosticCode::NoDependencyPath.id(), "warning")
            }
            Self::Pair(_) => ("pair", "", ""),
            _ => return Err(invalid()),
        };
        write!(
            out,
            r#"{{"schema":"millrace.research","version":{RESEARCH_VERSION},"model_revision":"{}","experiment":"{}","observer":"privileged_research","horizon":"one_decision","kind":"{kind}","diagnostics":["#,
            scope.model_revision, scope.experiment
        )?;
        if !code.is_empty() {
            write!(out, r#"{{"code":"{code}","outcome":"{outcome}"}}"#)?;
        }
        out.write_all(b"],")?;
        match self {
            Self::Rejected { error, assignments } => {
                let CompileError::Constraint {
                    root,
                    reference,
                    reason: ConstraintError::Violation { left, op, right },
                } = *error
                else {
                    return Err(invalid());
                };
                out.write_all(br#""run":null,"plan_created":false,"#)?;
                violation(&mut out, root, reference, left, op, right, assignments)?;
            }
            Self::Aborted { error, assignments } => {
                let EvalError::Requirement {
                    row,
                    instance,
                    root,
                    reference,
                    left,
                    op,
                    right,
                } = *error
                else {
                    return Err(invalid());
                };
                write!(
                    out,
                    r#""published":false,"row":"{row}","instance":"{}","#,
                    instance.0
                )?;
                violation(&mut out, root, reference, left, op, right, assignments)?;
            }
            Self::Open(proof) => {
                out.write_all(br#""conclusion":null,"#)?;
                derivation::write_proof(&mut out, proof)?;
            }
            Self::Observation(report, obs) => {
                analysis::write_observation(&mut out, report, *obs)?;
                out.write_all(b",")?;
                analysis::write_report(&mut out, report)?;
            }
            Self::Pair(pair) => analysis::write_pair(&mut out, pair)?,
        }
        out.write_all(b"}")
    }
}

fn reference(out: &mut impl Write, r: AssumptionRef) -> io::Result<()> {
    write!(out, r#"{{"id":"{}","revision":{}}}"#, r.id.0, r.revision)
}
fn comparison(op: Comparison) -> &'static str {
    match op {
        Comparison::Equal => "eq",
        Comparison::Less => "lt",
        Comparison::AtMost => "le",
        Comparison::Greater => "gt",
        Comparison::AtLeast => "ge",
    }
}

fn violation(
    out: &mut impl Write,
    root: RootId,
    r: AssumptionRef,
    left: ScalarValue,
    op: Comparison,
    right: ScalarValue,
    assignments: &[(InputId, ScalarValue)],
) -> io::Result<()> {
    write!(out, r#""root":"{}","requirement":"#, root.0)?;
    reference(out, r)?;
    write!(out, r#","op":"{}","left":"#, comparison(op))?;
    scalar(out, left)?;
    out.write_all(br#","right":"#)?;
    scalar(out, right)?;
    out.write_all(br#","assignments":["#)?;
    for (i, (id, v)) in assignments.iter().enumerate() {
        separator(out, i)?;
        write!(out, r#"{{"input":"{}","value":"#, id.0)?;
        scalar(out, *v)?;
        out.write_all(b"}")?;
    }
    out.write_all(b"]")
}
