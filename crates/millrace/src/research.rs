//! Trusted host assembly. Select readable input IDs before executing.
//! Capture actual assignments at the failing boundary, never from a
//! caller-provided list of values after the run has been edited.
use crate::{
    ActivationError, BindingSource, Column, CompileError, ConstraintError, EvalError,
    ExecutionPlan, InputAccess, InputId, InputSite, ModelIr, Observation, ResearchEnvelope,
    ResearchSession, RootId, ScalarValue, Selection, Simulation, SupportAnalysis,
    ThresholdDerivation, compile_outputs,
};
use millrace_assumption_resolver::resolve_input;
use millrace_protocol::ResearchRecord;
use std::io;

pub struct ResearchAttempt<'s, T, E> {
    pub result: Result<T, E>,
    /// Present only for a requirement violation supported by this schema.
    pub evidence: Option<ResearchEnvelope<'s, 'static, 'static, 'static>>,
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "unavailable assignment in research projection",
    )
}

pub fn compile_research<'s>(
    session: &'s ResearchSession,
    model: &ModelIr,
    roots: &[RootId],
    inputs: &[InputId],
) -> io::Result<ResearchAttempt<'s, ExecutionPlan, CompileError>> {
    let capture = session.begin()?;
    let result = compile_outputs(model, roots);
    let mut evidence = None;
    if let Err(
        error @ CompileError::Constraint {
            root,
            reference,
            reason: ConstraintError::Violation { .. },
        },
    ) = result
    {
        let mut assignments = Vec::with_capacity(inputs.len());
        for &id in inputs {
            let input = resolve_input(model, root, InputSite::Constraint(reference), id)
                .map_err(|_| invalid())?;
            let BindingSource::Fixed(value) = input.binding.source else {
                return Err(invalid());
            };
            if input.binding.access != InputAccess::Readable
                || input.binding.check_value(value).is_err()
            {
                return Err(invalid());
            }
            assignments.push((id, value));
        }
        evidence = Some(capture.capture(ResearchRecord::Rejected { error, assignments })?);
    }
    Ok(ResearchAttempt { result, evidence })
}

/// A successful activation publishes normally and returns its sequence.
/// The failed row is a population index even for sparse selections.
pub fn activate_research<'s>(
    session: &'s ResearchSession,
    run: &mut Simulation<'_>,
    selection: Selection<'_>,
    inputs: &[InputId],
) -> io::Result<ResearchAttempt<'s, u64, ActivationError>> {
    let capture = session.begin()?;
    let result = run.activate(selection).map(|batch| batch.sequence());
    let mut evidence = None;
    if let Err(ActivationError::Evaluation(error @ EvalError::Requirement { row, instance, .. })) =
        result
    {
        if run.population().instances().get(row) != Some(&instance) {
            return Err(invalid());
        }
        let mut assignments = Vec::with_capacity(inputs.len());
        for &id in inputs {
            let input = run
                .plan()
                .inputs()
                .iter()
                .find(|i| i.id == id && i.binding.access == InputAccess::Readable)
                .ok_or_else(invalid)?;
            let value = match input.binding.source {
                BindingSource::Fixed(v) => v,
                BindingSource::Column(col) => {
                    match run.population().column(col).ok_or_else(invalid)? {
                        Column::Integer(v) => ScalarValue::Integer(v[row]),
                        Column::Boolean(v) => ScalarValue::Boolean(v[row]),
                        Column::Rational(v) => ScalarValue::Ratio {
                            numerator: v[row].numerator(),
                            denominator: v[row].denominator(),
                        },
                    }
                }
            };
            assignments.push((id, value));
        }
        evidence = Some(capture.capture(ResearchRecord::Aborted { error, assignments })?);
    }
    Ok(ResearchAttempt { result, evidence })
}

pub fn capture_open<'s, 'a, 'q, 'm>(
    session: &'s ResearchSession,
    proof: &'a ThresholdDerivation<'q, 'm>,
) -> io::Result<ResearchEnvelope<'s, 'a, 'q, 'm>> {
    session.begin()?.capture(ResearchRecord::Open(proof))
}

pub fn capture_observation<'s, 'a, 'q, 'm>(
    session: &'s ResearchSession,
    report: &'a SupportAnalysis<'q, 'm>,
    observation: Observation,
) -> io::Result<ResearchEnvelope<'s, 'a, 'q, 'm>> {
    session
        .begin()?
        .capture(ResearchRecord::Observation(report, observation))
}
