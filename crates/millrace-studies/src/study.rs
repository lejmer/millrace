//! Compile and run static, single-instance studies over the shared VM.
mod demand;
mod information;

pub use information::{Discharge, InformationPlan, analyze_information, check as check_information};

mod retention;
mod threshold;

pub use retention::Retention;

enum Storage<'a> {
    Collect,
    Metered(&'a mut Retention),
    Frontier,
}

use crate::{Backend, BoundModel, Cell, InputId, ModelProgram, Rational as Q, RootId, validate_outputs};
use millrace_diagnostics::{DiagnosticCode as Code, Issue, IssueKind as E};
use millrace_experiments::cases::Cases;
pub use millrace_experiments::cases::{Case, Inputs, Trial, cell};
use millrace_hypotheses::supports::{Partition, Proof, Search};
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
    Supports(Vec<Proof>),
    PartialSupports(Vec<Proof>, Box<Search>),
    Frontier(Box<SupportStudy>),
}

impl Finding {
    /// Classify the conclusion independently of any retained proof prefix.
    pub fn outcome(&self) -> millrace_hypotheses::Outcome {
        use millrace_hypotheses::Outcome;

        match self {
            Self::Empty => Outcome::Empty,
            Self::Records => Outcome::Records,
            Self::Entailed => Outcome::Entailed,
            Self::Refuted => Outcome::Refuted,
            Self::Open => Outcome::Open,
            Self::Derived(d) if d.complete() => Outcome::Derived,
            Self::Derived(_) => Outcome::Open,
            Self::Supports(_) => Outcome::Supports,
            Self::PartialSupports(..) | Self::Frontier(_) => Outcome::Partial,
        }
    }
}

/// A prepared partition with compact witness locations. Case outputs
/// are discarded immediately. Reconstruct only inputs requested for display.
pub struct SupportStudy {
    pub search: Search,
    pub witnesses: Witnesses,
}

pub struct Witnesses {
    cases: Cases,
    ordinals: Vec<usize>,
    axis: Vec<Q>,
}

impl Witnesses {
    pub fn inputs(&self, row: usize) -> Option<Inputs> {
        let mut inputs = self.cases.point(*self.ordinals.get(row)?);

        if let Some(axis) = self.cases.interval {
            inputs.insert(axis.id, Cell::Ratio(self.axis[row]));
        }

        Some(inputs)
    }
}

/// Defines the strongest result the selected procedure may establish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    ExactFinite,
    GuardedThreshold,
    ConditionalPartition,
    CounterexampleOnly,
}

pub struct Report(StudyEvidence);

impl std::ops::Deref for Report {
    type Target = StudyEvidence;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[non_exhaustive]
pub struct StudyEvidence {
    /// Eligible evaluations, including rows discarded after refutation
    /// and witnesses represented by a compact support partition.
    pub eligible: usize,
    /// Domain coverage is independent of support-search completion.
    pub domain_complete: bool,
    pub capability: Capability,
    pub finding: Finding,
    pub cases: Vec<Case>,
    pub excluded: usize,
    pub diagnostics: Vec<Issue>,
}

impl Report {
    /// Transfer the retained rows and search cursor to a streaming consumer.
    /// Detached evidence cannot be promoted back into a checked report.
    pub fn into_evidence(self) -> StudyEvidence {
        self.0
    }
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
            cases: usize::MAX,
            steps: usize::MAX,
            subsets: usize::MAX,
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

fn warnings(model: &BoundModel, study: &Study, cases: &Cases) -> Result<Vec<Issue>, Issue> {
    let mut warnings = vec![];

    if !cases.treatment.is_empty() {
        for (key, read, site) in &study.records {
            let depends = match read {
                Read::Port(i) => cases.treatment.contains_key(i),
                Read::Output(_) if model.computation.is_some() => continue,
                Read::Output(r) => {
                    let selection = validate_outputs(&model.ir, &[*r])
                        .map_err(|_| Issue::source(*site, E::TypeMismatch, key.as_str()))?;

                    cases
                        .treatment
                        .keys()
                        .any(|i| selection.dependencies().input_index(*i).is_some())
                }
                Read::Fixed(_) => false,
            };

            let cancellation = if let Read::Output(r) = read {
                matches!(
                    model.ir.expressions[&model.ir.roots[r]],
                    crate::ExpressionIr::Binary { op: crate::BinaryOperator::Subtract, left, right }
                        if left == right
                )
            } else {
                false
            };

            if depends && cancellation {
                warnings.push(Issue::source(*site, E::Existing(Code::CancelledDependency), key.as_str()))
            }

            if !depends {
                warnings.push(Issue::source(*site, E::Existing(Code::NoDependencyPath), key.as_str()))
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

/// A missing proposition must never turn into a vacuous proof, even
/// when a programmatic author bypasses the text binder.
fn validate_request(study: &Study) -> Result<(), Issue> {
    use millrace_model_ir::study::Form;

    let valid = match study.request {
        Request::Record => study.form == Form::Experiment && !study.records.is_empty(),
        Request::Prove => study.form != Form::Experiment,
        Request::Counterexample => study.form == Form::Hypothesis,
        Request::Supports | Request::Derive(_) => study.form == Form::Query,
    };

    if !valid
        || study.target.is_some() != (study.request != Request::Record)
        || (study.request != Request::Supports && !study.candidates.is_empty())
    {
        return Err(Issue::new(study.site, E::Existing(Code::InvalidExperiment)));
    }

    Ok(())
}

/// Validate the fixed study configuration before a symbolic or concrete request.
/// Keep the per-arm checks on the activation path.
pub fn check(model: &BoundModel, study: &Study, backend: &dyn Backend) -> Result<Vec<Issue>, Issue> {
    validate_request(study)?;
    information::check(model, study)?;

    for (producer, site) in study.producers.values() {
        if let Producer::Observation { query, .. } = producer {
            millrace_type_checker::routine::check(&query.selector, |_| {}).map_err(|e| e.diagnostic(*site))?;
        }
    }

    let cases = Cases::build(study, Budget::default().cases)?;

    let fixed = cases
        .fixed
        .iter()
        .filter(|(k, _)| !cases.treatment.contains_key(k))
        .map(|(&k, &v)| (k, v))
        .collect();

    if !study
        .producers
        .values()
        .any(|(p, _)| matches!(p, Producer::Observation { evidence: None, .. }))
        && !study.requirements.is_empty()
        && cases.count == 1
        && cases.interval.is_none()
        && !matches!(study.request, Request::Derive(_))
    {
        // Fixed study contracts can be discharged without enumerating a domain.
        run(model, study, backend, Budget::default())?;
    } else if study.requirements.iter().any(|o| o.mandatory) {
        return Err(Issue::new(study.site, E::Existing(Code::UnprovenRequirement)));
    }

    if study.filters.is_empty()
        && let Some(program) = selected(model, study)?
    {
        program.prepare_with_fixed(backend, &fixed)?;
    }

    warnings(model, study, &cases)
}

pub fn run(model: &BoundModel, study: &Study, backend: &dyn Backend, budget: Budget) -> Result<Report, Issue> {
    run_cancellable(model, study, backend, budget, &|| false)
}

/// Cancellation during case construction leaves an open obligation.
/// Once the partition is complete the frontier can be resumed directly.
pub fn run_cancellable(
    model: &BoundModel,
    study: &Study,
    backend: &dyn Backend,
    budget: Budget,
    token: &dyn millrace_base::Cancellation,
) -> Result<Report, Issue> {
    execute(model, study, backend, budget, token, Storage::Collect, |_| {})
}

/// Enforce one shared storage allowance across retained reports.
/// Admission failure is a resource error, never a partial scientific finding.
pub fn run_metered(
    model: &BoundModel,
    study: &Study,
    backend: &dyn Backend,
    budget: Budget,
    token: &dyn millrace_base::Cancellation,
    retention: &mut Retention,
) -> Result<Report, Issue> {
    execute(model, study, backend, budget, token, Storage::Metered(retention), |_| {})
}

/// For support queries return a frontier instead of materialising the
/// answers. The caller budgets branch visits when advancing the search.
/// All other requests have the same semantics as `run_cancellable`.
pub fn prepare_streaming(
    model: &BoundModel,
    study: &Study,
    backend: &dyn Backend,
    budget: Budget,
    token: &dyn millrace_base::Cancellation,
) -> Result<Report, Issue> {
    prepare_observed(model, study, backend, budget, token, |_| {})
}

/// Milestones are emitted outside kernels. A count covers attempted
/// cases, including exclusions. Interval partitions have no known total.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Evaluating,
    Deriving,
    Cases {
        completed: usize,
        total: Option<usize>,
    },
}

/// The observer cannot affect the budget, case order or completeness.
pub fn prepare_observed(
    model: &BoundModel,
    study: &Study,
    backend: &dyn Backend,
    budget: Budget,
    token: &dyn millrace_base::Cancellation,
    observe: impl FnMut(Progress),
) -> Result<Report, Issue> {
    execute(model, study, backend, budget, token, Storage::Frontier, observe)
}

fn execute(
    model: &BoundModel,
    study: &Study,
    backend: &dyn Backend,
    budget: Budget,
    token: &dyn millrace_base::Cancellation,
    mut storage: Storage<'_>,
    mut observe: impl FnMut(Progress),
) -> Result<Report, Issue> {
    validate_request(study)?;

    if let Some((_, site)) = study
        .producers
        .values()
        .find(|(p, _)| matches!(p, Producer::Observation { evidence: None, .. }))
    {
        return Err(Issue::new(*site, E::Missing));
    }

    let safety = analyze_information(model, study)?;
    let cases = Cases::build(study, budget.cases)?;
    let compact = matches!(storage, Storage::Frontier) && study.request == Request::Supports;
    let limit = || Issue::new(study.site, E::ResourceLimit);

    let candidates = if study.request == Request::Supports {
        study.candidates.len()
    } else {
        0
    };

    if let Storage::Metered(meter) = &mut storage
        && !meter.charge(candidates.saturating_mul(128))
    {
        return Err(limit());
    }

    let mut ordinals = vec![];
    let mut axis_values = vec![];

    let capability = match study.request {
        Request::Derive(_) => Capability::GuardedThreshold,
        Request::Supports if cases.interval.is_some() => Capability::ConditionalPartition,
        _ if cases.interval.is_some_and(|x| x.lo != x.hi) => Capability::CounterexampleOnly,
        _ => Capability::ExactFinite,
    };

    let mut report = StudyEvidence {
        eligible: 0,
        domain_complete: cases.count == 0,
        capability,
        finding: Finding::Empty,
        cases: vec![],
        excluded: 0,
        diagnostics: warnings(model, study, &cases)?,
    };

    if cases.count == 0 {
        return Ok(Report(report));
    }

    let open = |mut report: StudyEvidence| {
        report.finding = Finding::Open;

        report.diagnostics.push(Issue::new(
            study.site,
            E::Existing(if study.request == Request::Supports {
                Code::OpenSupportSearch
            } else {
                Code::OpenThreshold
            }),
        ));

        Ok(Report(report))
    };

    if token.cancelled() {
        return open(report);
    }

    if let Request::Derive(variable) = study.request {
        if model.computation.is_some() {
            return open(report);
        }

        if let Some(p) = selected(model, study)? {
            p.prepare_with_fixed(backend, &cases.fixed)?;
        }

        if safety.residual().next().is_some()
            || !study.filters.is_empty()
            || !study.requirements.is_empty()
            || cases.count != 1
            || cases.interval.is_some()
        {
            return open(report);
        }

        observe(Progress::Deriving);

        let proof = threshold::derive(model, study, &cases.fixed, variable, budget.steps)?;

        if let Storage::Metered(meter) = &mut storage
            && !meter.charge(proof.steps.capacity().saturating_mul(size_of::<crate::DerivationStep>()))
        {
            return Err(limit());
        }

        if !proof.complete() {
            report
                .diagnostics
                .push(Issue::new(study.site, E::Existing(Code::OpenThreshold)))
        }

        report.finding = Finding::Derived(proof);

        return Ok(Report(report));
    }

    let stages = demand::compile(&safety, &cases, backend)?;
    let run = stages.prepare();
    let mut workers = run.workers(study.guards.len());
    let mut labels = Partition::new(study.candidates.len());
    let mut exhaustive = true;

    observe(Progress::Evaluating);

    let mut attempted = 0usize;

    for i in 0..cases.count {
        let mut point = cases.point(i);

        let partition;

        let points: &[Q] = if let Some(axis) = cases.interval {
            if axis.lo == axis.hi {
                &[axis.lo]
            } else if study.request == Request::Record {
                return Err(Issue::new(study.site, E::Existing(Code::InvalidExperiment)));
            } else if study.request == Request::Supports {
                if model.computation.is_some() {
                    return open(report);
                }

                let Some(points) = threshold::partition(model, study, &point, axis, budget.steps)? else {
                    return open(report);
                };

                partition = points;

                &partition
            } else {
                exhaustive = false;

                // A counterexample establishes refutation. Failure to find one
                // at the midpoint and endpoints never establishes a proof.
                partition = [
                    Some(axis.lo),
                    axis.middle(),
                    axis.inclusive.then_some(axis.hi),
                ]
                .into_iter()
                .flatten()
                .collect();

                &partition
            }
        } else {
            &[0.into()]
        };

        'point: for (index, &q) in points.iter().enumerate() {
            if attempted != 0 && attempted.is_multiple_of(256) {
                observe(Progress::Cases {
                    completed: attempted,
                    total: cases.interval.is_none().then_some(cases.count),
                });
            }

            attempted += 1;

            if token.cancelled() || report.cases.len() + ordinals.len() + report.excluded >= budget.cases {
                return open(report);
            }

            if let Some(axis) = cases.interval {
                point.insert(axis.id, Cell::Ratio(q));
            }

            // Only earlier interval probes need to preserve the point for reuse.
            let inputs = if index + 1 == points.len() {
                std::mem::take(&mut point)
            } else {
                point.clone()
            };

            let treatment = (!cases.treatment.is_empty()).then(|| {
                let mut treated = inputs.clone();

                treated.extend(&cases.treatment);

                Trial { inputs: treated, outputs: BTreeMap::new() }
            });

            let baseline = Trial { inputs, outputs: BTreeMap::new() };
            let mut case = Case { baseline, treatment };

            if !run.evaluate(&mut case, &mut workers)? {
                report.excluded += 1;
                continue 'point;
            }

            report.eligible += 1;

            let yes = if let Some(target) = study.target {
                case.test(target)?
            } else {
                true
            };

            if let Storage::Metered(meter) = &mut storage
                && !meter.case(&case, candidates)
            {
                return Err(limit());
            }

            if !yes && matches!(study.request, Request::Counterexample | Request::Prove) {
                report.domain_complete = exhaustive && i + 1 == cases.count && index + 1 == points.len();
                report.finding = Finding::Refuted;
                report.cases.clear();
                report.cases.push(case);

                return Ok(Report(report));
            }

            if study.request == Request::Supports {
                labels.push(yes, |i| case.test(study.candidates[i].predicate))?;
            }

            if compact {
                ordinals.push(i);

                if cases.interval.is_some() {
                    axis_values.push(q);
                }
            } else {
                report.cases.push(case)
            }
        }
    }

    drop(workers);
    drop(run);
    drop(stages);

    if !exhaustive {
        return open(report);
    }

    report.domain_complete = true;

    if !ordinals.is_empty() {
        report.finding = Finding::Frontier(Box::new(SupportStudy {
            search: Search::new(labels),
            witnesses: Witnesses { cases, ordinals, axis: axis_values },
        }));

        return Ok(Report(report));
    }

    if report.cases.is_empty() {
        return Ok(Report(report));
    }

    report.finding = match study.request {
        Request::Record => Finding::Records,
        Request::Supports => {
            let mut search = Search::new(labels);
            let mut proofs = Vec::new();

            let invalid = || Issue::new(study.site, E::Existing(Code::UnprovenRequirement));

            search.publish_verified(budget.subsets, token, invalid, |p| {
                if let Storage::Metered(meter) = &mut storage
                    && !meter.proof(&p)
                {
                    return Err(limit());
                }

                proofs.push(p);

                Ok(())
            })?;

            if search.complete() {
                Finding::Supports(proofs)
            } else {
                report
                    .diagnostics
                    .push(Issue::new(study.site, E::Existing(Code::OpenSupportSearch)));

                Finding::PartialSupports(proofs, Box::new(search))
            }
        }
        Request::Prove | Request::Counterexample => Finding::Entailed,
        Request::Derive(_) => unreachable!(),
    };

    Ok(Report(report))
}
