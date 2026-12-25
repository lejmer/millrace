//! Compile and run static, single-instance studies over the shared VM.
mod threshold;
use crate::{
    Backend, BoundModel, Cell, InputId, ModelProgram, PreparedActivation, Rational as Q, RootId,
    validate_outputs,
};
use millrace_diagnostics::{DiagnosticCode as Code, Issue, IssueKind as E};
use millrace_experiments::cases::Cases;
pub use millrace_experiments::cases::{Case, Inputs, Trial};
use millrace_hypotheses::{SupportWitnesses, minimal_witnesses};
pub use millrace_model_ir::study::{Producer, Read, Request, Study, Test};
use std::collections::{BTreeMap, BTreeSet};
pub use threshold::Derivation;

pub enum Finding {
    Empty,
    Records,
    Entailed,
    Refuted,
    Open,
    Derived(Derivation),
    Supports(Vec<SupportWitnesses>),
}
pub struct Report {
    pub finding: Finding,
    pub cases: Vec<Case>,
    pub excluded: usize,
    pub diagnostics: Vec<Issue>,
}
#[derive(Clone, Copy)]
pub struct Budget {
    pub cases: usize,
    pub steps: usize,
    pub subsets: usize,
}
impl Default for Budget {
    fn default() -> Self {
        Self {
            cases: 65536,
            steps: 1024,
            subsets: 65536,
        }
    }
}
fn reads(t: &Test) -> [Read; 2] {
    [t.left.read, t.right.read]
}
fn select<'m>(
    model: &'m BoundModel,
    study: &Study,
    items: impl Iterator<Item = Read>,
) -> Result<Option<ModelProgram<'m>>, Issue> {
    let roots: BTreeSet<_> = items
        .filter_map(|r| {
            if let Read::Output(i) = r {
                Some(i)
            } else {
                None
            }
        })
        .collect();
    if roots.is_empty() {
        return Ok(None);
    }
    let ids: Vec<RootId> = roots.into_iter().collect();
    ModelProgram::compile(model, &ids, study.site).map(Some)
}
fn evaluate(
    case: &mut Case,
    program: Option<&mut crate::activation::ActivationWorker<'_>>,
) -> Result<(), Issue> {
    if let Some(program) = program {
        for arm in std::iter::once(&mut case.baseline).chain(case.treatment.as_mut()) {
            arm.outputs.extend(program.evaluate(&arm.inputs)?)
        }
    }
    Ok(())
}
fn warnings(model: &BoundModel, study: &Study, cases: &Cases) -> Result<Vec<Issue>, Issue> {
    let mut warnings = vec![];
    if !cases.treatment.is_empty() {
        for (key, read, site) in &study.records {
            let depends = match read {
                Read::Port(i) => cases.treatment.contains_key(i),
                Read::Output(r) => {
                    let selection = validate_outputs(&model.ir, &[*r])
                        .map_err(|_| Issue::new(*site, E::TypeMismatch, key.as_str()))?;
                    cases
                        .treatment
                        .keys()
                        .any(|i| selection.dependencies().input_index(*i).is_some())
                }
                Read::Fixed(_) => false,
            };
            let cancellation = if let Read::Output(r) = read {
                matches!(model.ir.expressions[&model.ir.roots[r]],crate::ExpressionIr::Binary{op:crate::BinaryOperator::Subtract,left,right} if left==right)
            } else {
                false
            };
            if depends && cancellation {
                warnings.push(Issue::new(
                    *site,
                    E::Existing(Code::CancelledDependency),
                    key.as_str(),
                ))
            }
            if !depends {
                warnings.push(Issue::new(
                    *site,
                    E::Existing(Code::NoDependencyPath),
                    key.as_str(),
                ))
            }
        }
    }
    Ok(warnings)
}
fn selected<'a>(model: &'a BoundModel, study: &Study) -> Result<Option<ModelProgram<'a>>, Issue> {
    select(
        model,
        study,
        study
            .records
            .iter()
            .map(|r| r.1)
            .chain(study.target.iter().flat_map(reads))
            .chain(study.candidates.iter().flat_map(|c| reads(&c.predicate))),
    )
}
/// Validate the fixed study configuration before a symbolic or concrete request.
/// Keep the per-arm checks on the activation path.
pub fn check(
    model: &BoundModel,
    study: &Study,
    backend: &dyn Backend,
) -> Result<Vec<Issue>, Issue> {
    let cases = Cases::build(study, Budget::default().cases)?;
    let fixed = cases
        .fixed
        .iter()
        .filter(|(k, _)| !cases.treatment.contains_key(k))
        .map(|(&k, &v)| (k, v))
        .collect();
    if let Some(program) = selected(model, study)? {
        program.prepare_with_fixed(backend, &fixed)?;
    }
    warnings(model, study, &cases)
}
pub fn run(
    model: &BoundModel,
    study: &Study,
    backend: &dyn Backend,
    budget: Budget,
) -> Result<Report, Issue> {
    let cases = Cases::build(study, budget.cases)?;
    let mut report = Report {
        finding: Finding::Empty,
        cases: vec![],
        excluded: 0,
        diagnostics: warnings(model, study, &cases)?,
    };
    if cases.count == 0 {
        return Ok(report);
    }
    let open = |mut report: Report| {
        report.finding = Finding::Open;
        report
            .diagnostics
            .push(Issue::new(study.site, E::Existing(Code::OpenThreshold), ""));
        Ok(report)
    };
    if let Request::Derive(variable) = study.request {
        if let Some(p) = selected(model, study)? {
            p.prepare_with_fixed(backend, &cases.fixed)?;
        }
        if !study.filters.is_empty()
            || !study.requirements.is_empty()
            || cases.count != 1
            || cases.interval.is_some()
        {
            return open(report);
        }
        let proof = threshold::derive(model, study, &cases.fixed, variable, budget.steps)?;
        if !proof.complete() {
            report
                .diagnostics
                .push(Issue::new(study.site, E::Existing(Code::OpenThreshold), ""))
        }
        report.finding = Finding::Derived(proof);
        return Ok(report);
    }
    if study.candidates.len() >= usize::BITS as usize
        || 1usize << study.candidates.len() > budget.subsets
    {
        return open(report);
    }
    let guards = study
        .requirements
        .iter()
        .chain(&study.filters)
        .map(|test| select(model, study, reads(test).into_iter()))
        .collect::<Result<Vec<_>, _>>()?;
    let result = selected(model, study)?;
    let fixed = cases
        .fixed
        .iter()
        .filter(|(k, _)| !cases.treatment.contains_key(k))
        .map(|(&k, &v)| (k, v))
        .collect::<Inputs>();
    let guards = guards
        .iter()
        .map(|p| {
            p.as_ref()
                .map(|plan| plan.prepare_with_fixed(backend, &fixed))
                .transpose()
        })
        .collect::<Result<Vec<_>, _>>()?;
    let result = result
        .as_ref()
        .map(|plan| plan.prepare_with_fixed(backend, &fixed))
        .transpose()?;
    let mut workers: Vec<_> = guards
        .iter()
        .map(|p| p.as_ref().map(PreparedActivation::worker))
        .collect();
    let mut worker = result.as_ref().map(PreparedActivation::worker);
    let mut labels = vec![];
    let mut exhaustive = true;
    for i in 0..cases.count {
        let mut point = cases.point(i);
        let points = if let Some(axis) = cases.interval {
            if axis.lo == axis.hi {
                vec![axis.lo]
            } else if study.request == Request::Record {
                return Err(Issue::new(
                    study.site,
                    E::Existing(Code::InvalidExperiment),
                    "",
                ));
            } else if study.request == Request::Supports {
                let Some(points) = threshold::partition(model, study, &point, axis, budget.steps)?
                else {
                    return open(report);
                };
                points
            } else {
                exhaustive = false;
                // A counterexample establishes refutation. Failure to find one
                // at the midpoint and endpoints never establishes a proof.
                [
                    Some(axis.lo),
                    axis.middle(),
                    axis.inclusive.then_some(axis.hi),
                ]
                .into_iter()
                .flatten()
                .collect()
            }
        } else {
            vec![0.into()]
        };
        'point: for q in points {
            if report.cases.len() + report.excluded >= budget.cases {
                return open(report);
            }
            if let Some(axis) = cases.interval {
                point.insert(axis.id, Cell::Ratio(q));
            }
            let trial = || Trial {
                inputs: point.clone(),
                outputs: BTreeMap::new(),
            };
            let mut case = Case {
                baseline: trial(),
                treatment: (!cases.treatment.is_empty()).then(|| {
                    let mut t = trial();
                    t.inputs.extend(&cases.treatment);
                    t
                }),
            };
            for (j, (test, program)) in study
                .requirements
                .iter()
                .chain(&study.filters)
                .zip(&mut workers)
                .enumerate()
            {
                evaluate(&mut case, program.as_mut())?;
                if !case.test(*test)? {
                    if j < study.requirements.len() {
                        return Err(Issue::new(
                            test.site,
                            E::Existing(Code::RequirementViolated),
                            "",
                        ));
                    }
                    report.excluded += 1;
                    continue 'point;
                }
            }
            evaluate(&mut case, worker.as_mut())?;
            let yes = if let Some(target) = study.target {
                case.test(target)?
            } else {
                true
            };
            if !yes && matches!(study.request, Request::Counterexample | Request::Prove) {
                report.finding = Finding::Refuted;
                report.cases.clear();
                report.cases.push(case);
                return Ok(report);
            }
            let mut mask = 0;
            for (i, candidate) in study.candidates.iter().enumerate() {
                if case.test(candidate.predicate)? {
                    mask |= 1usize << i
                }
            }
            labels.push((mask, yes));
            report.cases.push(case)
        }
    }
    if !exhaustive {
        return open(report);
    }
    if report.cases.is_empty() {
        return Ok(report);
    }
    report.finding = match study.request {
        Request::Record => Finding::Records,
        Request::Supports => Finding::Supports(
            minimal_witnesses(study.candidates.len(), labels, budget.subsets)
                .map_err(|_| Issue::new(study.site, E::ResourceLimit, ""))?,
        ),
        Request::Prove | Request::Counterexample => Finding::Entailed,
        Request::Derive(_) => unreachable!(),
    };
    Ok(report)
}
