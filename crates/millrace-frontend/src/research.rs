//! Bind the manifest to an existing scalar mechanism. The VM produces
//! the discovery domain before any empirical values are joined.
mod generate;

use crate::Workspace;
use millrace_assumption_ir::register::{Content, Context, Rule};
use millrace_assumption_resolver::register::Register;
use millrace_backend::Backend;
use millrace_base::{Cancellation, Cancelled};
use millrace_compilation::validate_outputs;
use millrace_diagnostics::{Issue, IssueKind as E};
use millrace_experiments::empirical::exposure::{Disclosure, Memberships, Registration, Reservation, validate_groups};
use millrace_experiments::empirical::fit::{FeatureFit, Fit};
use millrace_experiments::empirical::{Dataset, Failure, Score};
use millrace_hypotheses::discovery::{Candidate, Discovery, Threshold};
use millrace_model_ir::BoundModel;
use millrace_runtime::Cell;
use millrace_source::SourceSpan;
use millrace_studies::ModelProgram;
use millrace_symbols::{Domain, Type};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    #[serde(default)]
    pub equivalence_margin: Option<f64>,
    #[serde(default)]
    pub memberships: Memberships,
    #[serde(default)]
    pub feature_fits: Vec<FeatureFit>,
    #[serde(default)]
    pub fits: BTreeMap<String, Fit>,
    #[serde(default)]
    pub registration: Option<Registration>,
    #[serde(default)]
    pub looks: Vec<usize>,
    pub version: u32,
    pub model: String,
    pub input: String,
    pub output: String,
    pub domain: Vec<i64>,
    pub context: Context,
    pub rules: Vec<Rule>,
    pub hints: Vec<Threshold>,
    pub budget: usize,
    pub prior_trials: usize,
    pub alpha: f64,
    pub proxy: Option<Proxy>,
    pub dataset: Option<Dataset>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub independent_blocks: Option<Vec<u64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proxy {
    pub predictor: String,
    pub outcome: String,
    pub population: String,
    pub horizon: u64,
    pub rationale: String,
    pub observer: u64,
}

#[derive(Clone, Copy)]
pub enum Stage {
    Resolve,
    Evaluate,
    Discover,
    Verify,
    Validate,
}

#[derive(Debug, Serialize)]
pub enum Status {
    Incomplete,
    NoMatch,
    SimulationOnly,
    RejectedData(Failure),
    Evaluated(Score),
}

#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct Report(ResearchEvidence);

impl std::ops::Deref for Report {
    type Target = ResearchEvidence;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Debug, Serialize)]
#[non_exhaustive]
pub struct ResearchEvidence {
    pub equivalence_margin: Option<f64>,
    pub equivalent_loss: Option<bool>,
    pub memberships: Memberships,
    pub feature_fits: Vec<FeatureFit>,
    pub fits: BTreeMap<String, Fit>,
    pub planned_looks: Vec<usize>,
    pub disclosure: Disclosure,
    pub registration: Option<Registration>,
    pub output_dependencies: Dependencies,
    pub contract_dependencies: Dependencies,
    pub method: &'static str,
    pub fingerprint: String,
    pub engine: &'static str,
    pub budget: usize,
    pub prior_trials: usize,
    pub method_version: u32,
    pub claim_scope: &'static str,
    pub score_method: &'static str,
    pub context: Context,
    pub assumptions: Vec<Rule>,
    pub module: String,
    pub model: String,
    pub input: String,
    pub output: String,
    pub domain: Vec<i64>,
    pub ranked: Vec<Candidate>,
    pub duplicates: usize,
    pub selected: Option<Threshold>,
    pub source: Option<String>,
    pub proxy: Option<Proxy>,
    pub vintage: Option<String>,
    pub alpha: f64,
    pub family: usize,
    pub status: Status,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Seal {
    evidence: [u8; 32],
    reused: bool,
}

/// Trusted host inputs. A submitted manifest cannot redirect the journal
/// or supply its own replay result.
pub struct Control<'a> {
    pub history: Option<&'a std::path::Path>,
    pub expected: Option<Seal>,
    pub stop: &'a dyn Cancellation,
}

fn interrupted(site: SourceSpan) -> Issue {
    Issue::new(site, E::Dynamics(millrace_diagnostics::dynamics::Fault::Cancellation, false))
}

impl Report {
    pub fn seal(&self) -> Result<Seal, bincode::Error> {
        Ok(Seal {
            evidence: self.evidence_digest()?,
            reused: self.disclosure == Disclosure::Reused,
        })
    }

    /// Commits to the checked scope, disclosure, inputs, selection and outcomes.
    /// This checksum is for comparison with a rerun, never authentication.
    pub fn evidence_digest(&self) -> Result<[u8; 32], bincode::Error> {
        let mut hash = Sha256::new().chain_update(b"millrace.threshold-evidence.v1");

        bincode::serialize_into(&mut hash, self)?;

        Ok(hash.finalize().into())
    }
}

/// A named code premise keeps its declaration span and the exact predicate
/// in the same catalogue as external inputs. It cannot be shadowed by data.
fn catalogue(w: &Workspace, module: &str, m: &BoundModel, job: &mut Job, site: SourceSpan) -> Result<Register, Issue> {
    let mut entries = std::mem::take(&mut job.rules);

    if entries.iter().any(|r| {
        !m.ports.contains_key(&r.target)
            || r.target == job.input
            || matches!(r.value, Content::Expression { .. })
            || r.id.starts_with("code.")
    }) {
        return Err(Issue::new(site, E::InvalidCall));
    }

    for (name, &value) in &m.defaults {
        if *name == job.input {
            continue;
        }

        let (unit, value) = match value {
            millrace_symbols::ScalarValue::Integer(n) => ("int", Content::Integer(n)),
            millrace_symbols::ScalarValue::Boolean(v) => ("bool", Content::Boolean(v)),
            _ => return Err(Issue::source(site, E::Unsupported, name)),
        };

        let at = m.port_sites[&m.ports[name].0];
        let doc = w.source(at.source().file).ok_or_else(|| Issue::new(site, E::Missing))?;

        entries.push(Rule {
            id: format!("code.{}.default.{name}", job.model),
            target: name.clone(),
            revision: u64::from(at.source().revision),
            category: "default".into(),
            statement: doc.text()[at.range()].to_owned(),
            origin: module.to_owned(),
            unit: unit.into(),
            value,
            rationale: "initializer".into(),
            start: 0,
            end: u64::MAX,
            available: 0,
            entity: None,
            information: None,
            private_to: None,
            priority: 0,
            overrides: vec![],
            alternatives: vec![],
            calibration: None,
            evidence: vec![],
            dependencies: vec![],
            trust: Default::default(),
        });
    }

    for (name, p) in &m.premises {
        let at = p.definition;
        let file = at.source().file;
        let source = w.source(file).ok_or_else(|| Issue::new(site, E::Missing))?;
        let key = format!("code.{}.{name}", job.model);

        entries.push(Rule {
            id: key.clone(),
            target: key,
            revision: p.revision.into(),
            category: p.category.clone(),
            statement: source.text()[at.range()].trim().to_owned(),
            origin: p.origin.clone().unwrap_or_else(|| module.to_owned()),
            rationale: p.rationale.clone().unwrap_or_else(|| "declared".into()),
            unit: "bool".into(),
            value: Content::Expression {
                file,
                start: at.range().start as u32,
                end: at.range().end as u32,
            },
            start: 0,
            end: u64::MAX,
            available: 0,
            entity: None,
            information: None,
            private_to: None,
            priority: 0,
            overrides: vec![],
            alternatives: vec![],
            calibration: None,
            evidence: vec![],
            dependencies: vec![],
            trust: Default::default(),
        });
    }

    Register::build(entries).map_err(|e| Issue::source(site, E::Ambiguous, format!("{e:?}")))
}

/// Structural dependencies over the validated graph. Sharing a predicate
/// does not by itself establish that its truth is necessary.
#[derive(Debug, Default, Serialize)]
pub struct Dependencies {
    pub inputs: Vec<String>,
    pub shared_predicates: Vec<String>,
}

fn dependencies(m: &BoundModel, roots: &[millrace_core::RootId], site: SourceSpan) -> Result<Dependencies, Issue> {
    use millrace_expression_ir::OperandIr;

    if roots.is_empty() {
        return Ok(Dependencies::default());
    }

    let selection = validate_outputs(&m.ir, roots).map_err(|_| Issue::new(site, E::TypeMismatch))?;
    let graph = selection.dependencies();

    let inputs = m
        .ports
        .iter()
        .filter(|(_, (id, _))| graph.input_index(*id).is_some())
        .map(|(name, _)| name.clone())
        .collect();

    let shared_predicates = m
        .premises
        .iter()
        .filter(|(_, p)| match p.test {
            OperandIr::Expression(id) => graph.expression_index(id).is_some(),
            OperandIr::Input(id) => graph.input_index(id).is_some(),
        })
        .map(|(name, _)| name.clone())
        .collect();

    Ok(Dependencies { inputs, shared_predicates })
}

struct Observations {
    active_fits: std::collections::BTreeSet<String>,
    assumptions: Vec<Rule>,
    output: Dependencies,
    contracts: Dependencies,
    points: Vec<(i64, bool)>,
}

fn points(
    m: &BoundModel,
    job: &Job,
    registry: &Register,
    site: SourceSpan,
    backend: &dyn Backend,
    stop: &dyn Cancellation,
) -> Result<Observations, Issue> {
    let invalid = || Issue::new(site, E::TypeMismatch);

    let (port, ty) = m.ports.get(&job.input).ok_or_else(invalid)?;

    let (root, result) = m.outputs.get(&job.output).ok_or_else(invalid)?;

    let int = Type::number(Domain::Int);

    if *ty != int || *result != Type::Bool || m.computation.is_some() {
        return Err(Issue::new(site, E::Unsupported));
    }

    let output = dependencies(m, &[*root], site)?;

    let checked: Vec<_> = m
        .contracts
        .iter()
        .filter(|c| c.output.is_none_or(|o| o == *root))
        .map(|c| c.test)
        .collect();

    let contracts = dependencies(m, &checked, site)?;

    if output.inputs.binary_search(&job.input).is_err() {
        return Err(Issue::new(site, E::InvalidCall));
    }

    let targets = [&output, &contracts].into_iter().flat_map(|d| {
        d.inputs
            .iter()
            .filter(|n| **n != job.input)
            .cloned()
            .chain(d.shared_predicates.iter().map(|name| format!("code.{}.{name}", job.model)))
    });

    let assumptions: Vec<_> = registry
        .evidence(targets, job.context)
        .map_err(|_| Issue::new(site, E::Missing))?
        .into_iter()
        .cloned()
        .collect();

    let mut roots = assumptions
        .iter()
        .filter_map(|rule| rule.calibration.as_deref().map(|name| (name, rule.available)))
        .peekable();

    let active_fits = if roots.peek().is_some() || !job.feature_fits.is_empty() {
        if job.proxy.as_ref().is_none_or(|proxy| proxy.observer != job.context.observer) {
            return Err(Issue::new(site, E::Inaccessible));
        }

        let data = job.dataset.as_ref().ok_or_else(|| Issue::new(site, E::Missing))?;

        data.check_lineage(&job.fits, roots, &job.feature_fits)
            .map_err(|_| Issue::new(site, E::InvalidObservation))?
            .into_iter()
            .map(str::to_owned)
            .collect()
    } else {
        Default::default()
    };

    let mut fixed = BTreeMap::new();

    for (name, (id, ty)) in &m.ports {
        if id == port || (output.inputs.binary_search(name).is_err() && contracts.inputs.binary_search(name).is_err()) {
            continue;
        }

        let entry = registry
            .resolve(name, job.context)
            .ok_or_else(|| Issue::source(site, E::Missing, name))?;

        let cell = match entry.value {
            Content::Integer(n) if *ty == int && entry.unit == "int" => Cell::Int(n),
            Content::Boolean(v) if *ty == Type::Bool && entry.unit == "bool" => Cell::Bool(v),
            _ => return Err(Issue::source(site, E::TypeMismatch, name)),
        };

        fixed.insert(*id, cell);
    }

    let program = ModelProgram::compile(m, &[*root], site)?;
    let prepared = program.prepare_with_fixed(backend, &fixed)?;
    let mut worker = prepared.worker();
    let mut values = Vec::with_capacity(job.domain.len());

    for &x in &job.domain {
        stop.check().map_err(|_| interrupted(site))?;
        fixed.insert(*port, Cell::Int(x));

        let Cell::Bool(v) = worker.evaluate(&fixed)?[root] else {
            return Err(invalid());
        };

        values.push((x, v));
    }

    Ok(Observations {
        active_fits,
        assumptions,
        output,
        contracts,
        points: values,
    })
}

impl Workspace {
    pub fn research_catalogue(&self, module: &str, mut job: Job, site: SourceSpan) -> Result<Register, Issue> {
        if job.version != 1 {
            return Err(Issue::new(site, E::InvalidCall));
        }

        let bad = || Issue::new(site, E::InvalidCall);
        let index = self.index(&|| false).unwrap();
        let symbol = index.resolve(module, &job.model).ok_or_else(bad)?;

        if symbol.name.as_ref() != job.model || symbol.module.as_ref() != module {
            return Err(bad());
        }

        let model = self.model(module, &job.model, &|| false).unwrap().ok_or_else(bad)?;
        let m = model.as_ref().as_ref().map_err(Clone::clone)?;

        let registry = catalogue(self, module, m, &mut job, site)?;

        // Reverse links are only needed when browsing the full catalogue.
        let ports: BTreeMap<_, _> = m.ports.iter().map(|(name, (id, _))| (*id, name)).collect();
        let mut reads = BTreeMap::<String, Vec<String>>::new();

        for (name, &root) in &m.premise_roots {
            let selected = validate_outputs(&m.ir, &[root]).map_err(|_| Issue::new(site, E::TypeMismatch))?;

            for used in selected.dependencies().first_input_uses() {
                if let Some(&port) = ports.get(&used.id) {
                    reads
                        .entry(port.clone())
                        .or_default()
                        .push(format!("code.{}.{name}", job.model));
                }
            }
        }

        Ok(registry.with_reads(reads))
    }

    pub fn research(&self, module: &str, job: Job, backend: &dyn Backend, site: SourceSpan) -> Result<Report, Issue> {
        self.research_with_progress(module, job, backend, site, |_| {})
    }

    pub fn research_with_progress(
        &self,
        module: &str,
        job: Job,
        backend: &dyn Backend,
        site: SourceSpan,
        progress: impl FnMut(Stage),
    ) -> Result<Report, Issue> {
        let control = Control { history: None, expected: None, stop: &|| false };

        self.run_research(module, job, backend, site, control, progress)
    }

    /// Recompute before granting callers access to any finding. Imported
    /// disclosure only narrows eligibility in the recipient's journal.
    pub fn run_research(
        &self,
        module: &str,
        mut job: Job,
        backend: &dyn Backend,
        site: SourceSpan,
        control: Control<'_>,
        mut progress: impl FnMut(Stage),
    ) -> Result<Report, Issue> {
        let Control { history, expected, stop } = control;
        let cancelled = |_: Cancelled| interrupted(site);

        let finish = |evidence| {
            stop.check().map_err(cancelled)?;

            let report = Report(evidence);

            if let Some(seal) = expected
                && report.seal().ok() != Some(seal)
            {
                return Err(Issue::new(site, E::InputChanged));
            }

            Ok(report)
        };

        let index = self.index(stop).map_err(cancelled)?;
        let bad = || Issue::new(site, E::InvalidCall);

        if job.version != 1
            || job
                .equivalence_margin
                .is_some_and(|m| !(0. < m && m < 1.) || job.alpha * 0.5 == 0.)
            || (!job.looks.is_empty() && (job.registration.is_none() || job.dataset.is_none() || job.proxy.is_none()))
            || job.domain.len() < 2
            || job.domain.len() > 65536
            || job.budget == 0
            || job.hints.len() > 65536
            || job.domain.windows(2).any(|p| p[0] >= p[1])
            || !(job.alpha > 0. && job.alpha < 1.)
            || job.context.effective == u64::MAX
        {
            return Err(bad());
        }

        let symbol = index.resolve(module, &job.model).ok_or_else(bad)?;

        if symbol.name.as_ref() != job.model || symbol.module.as_ref() != module {
            return Err(bad());
        }

        let model = self.model(module, &job.model, stop).map_err(cancelled)?.ok_or_else(bad)?;
        let m = model.as_ref().as_ref().map_err(Clone::clone)?;
        let mut hash = Sha256::new().chain_update(b"millrace.threshold-research.v1");

        bincode::serialize_into(&mut hash, &job).map_err(|_| bad())?;

        progress(Stage::Resolve);

        let registry = catalogue(self, module, m, &mut job, site)?;

        progress(Stage::Evaluate);

        let values = points(m, &job, &registry, site, backend, stop)?;

        progress(Stage::Discover);

        let mut search = Discovery::new(values.points, job.domain.len() * 2 + job.hints.len()).map_err(|_| bad())?;

        for &hint in job.hints.iter().take(job.budget) {
            stop.check().map_err(cancelled)?;
            search.hint(hint).map_err(|_| bad())?;
        }

        search
            .advance(job.budget.saturating_sub(job.hints.len()), stop)
            .map_err(|_| bad())?;

        stop.check().map_err(cancelled)?;

        let complete = search.complete();
        let duplicates = search.duplicates();
        let ranked = search.into_ranked();

        for (id, file) in self.files() {
            stop.check().map_err(cancelled)?;
            hash.update(id.to_le_bytes());
            hash.update((file.text().len() as u64).to_le_bytes());
            hash.update(file.text().as_bytes());
        }

        let family = job.prior_trials.checked_add(ranked.len()).ok_or_else(bad)?;

        let fingerprint: [u8; 32] = hash.clone().finalize().into();

        job.fits.retain(|name, _| values.active_fits.contains(name));

        let mut report = ResearchEvidence {
            equivalence_margin: job.equivalence_margin,
            equivalent_loss: None,
            memberships: std::mem::take(&mut job.memberships),
            feature_fits: std::mem::take(&mut job.feature_fits),
            fits: std::mem::take(&mut job.fits),
            planned_looks: job.looks.clone(),
            disclosure: Disclosure::Untracked,
            registration: job.registration.clone(),
            method: "finite-int-threshold-v1",
            fingerprint: format!("{:x}", hash.finalize()),
            engine: env!("CARGO_PKG_VERSION"),
            budget: job.budget,
            prior_trials: job.prior_trials,
            method_version: job.version,
            claim_scope: "mechanism_prediction_only",
            score_method: match (job.independent_blocks.is_some(), job.looks.is_empty()) {
                (true, true) => "majority_train_block_hoeffding_family_v1",
                (false, true) => "majority_train_paired_hoeffding_family_v1",
                (true, false) => "majority_train_block_hoeffding_planned_looks",
                (false, false) => "majority_train_paired_hoeffding_planned_looks",
            },
            context: job.context,
            assumptions: values.assumptions,
            output_dependencies: values.output,
            contract_dependencies: values.contracts,
            module: module.to_owned(),
            model: job.model.clone(),
            input: job.input.clone(),
            output: job.output.clone(),
            domain: job.domain.clone(),
            ranked,
            duplicates,
            selected: None,
            source: None,
            proxy: job.proxy.clone().filter(|p| p.observer == job.context.observer),
            vintage: None,
            alpha: job.alpha,
            family,
            status: Status::Incomplete,
        };

        if !complete {
            return finish(report);
        }

        let Some(chosen) = report.ranked.iter().find(|c| {
            c.errors == 0 && c.mechanism.cut > job.domain[0] && c.mechanism.cut <= *job.domain.last().unwrap()
        }) else {
            report.status = Status::NoMatch;

            return finish(report);
        };

        let rule = chosen.mechanism;

        progress(Stage::Verify);
        stop.check().map_err(cancelled)?;
        report.selected = Some(rule);
        report.source = Some(generate::checked(self, module, &job, &report, rule, backend, site)?);
        report.status = Status::SimulationOnly;

        if let (Some(proxy), Some(data)) = (&job.proxy, &job.dataset)
            && proxy.observer == job.context.observer
        {
            progress(Stage::Validate);
            report.vintage = Some(data.vintage.clone());

            if proxy.population != data.population
                || proxy.predictor != data.predictor
                || proxy.outcome != data.outcome
                || proxy.horizon != data.horizon
                || proxy.rationale.trim().is_empty()
                || data.unit != "int"
                || job.context.known >= data.split
                || job.context.effective >= data.split
            {
                report.status = Status::RejectedData(Failure::Schema);
            } else if let Err(reason) = validate_groups(data, job.independent_blocks.as_deref(), &report.memberships) {
                report.status = Status::RejectedData(reason);
            } else {
                if let Some(registration) = &report.registration {
                    let history = history.ok_or_else(|| Issue::new(site, E::Missing))?;

                    report.disclosure = Reservation {
                        request: fingerprint,
                        observer: job.context.observer,
                        reused: expected.is_some_and(|seal| seal.reused),
                        stop,
                    }
                    .commit(history, registration, data, &report.memberships)
                    .map_err(|e| match e.kind() {
                        std::io::ErrorKind::Interrupted => interrupted(site),
                        _ => Issue::new(site, E::InvalidCall),
                    })?;
                }

                stop.check().map_err(cancelled)?;

                let looks = if report.disclosure == Disclosure::Registered {
                    job.looks.as_slice()
                } else {
                    &[]
                };

                // Both claims use the same simultaneous interval. Charge
                // both tails at every look, including early stopping.
                let alpha = if job.equivalence_margin.is_some() {
                    job.alpha * 0.5
                } else {
                    job.alpha
                };

                report.status = match data.evaluate_plan(
                    rule,
                    &job.domain,
                    family,
                    alpha,
                    job.independent_blocks.as_deref(),
                    looks,
                ) {
                    Ok(mut score) => {
                        if report.disclosure != Disclosure::Registered {
                            report.score_method = if report.disclosure == Disclosure::Reused {
                                "majority_train_descriptive_reuse"
                            } else {
                                "majority_train_descriptive_untracked"
                            };

                            score = score.descriptive();
                        }

                        if let (Some(margin), Some(radius)) = (report.equivalence_margin, score.radius) {
                            report.equivalent_loss =
                                Some((score.gain.abs().next_up() + radius.next_up()).next_up() < margin);
                        }

                        Status::Evaluated(score)
                    }
                    Err(e) => Status::RejectedData(e),
                };
            }
        }

        finish(report)
    }
}
