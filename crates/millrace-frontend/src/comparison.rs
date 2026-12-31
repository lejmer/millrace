//! Paired evaluation over one source snapshot. Policy edits can change
//! parameters or services, never the measuring instrument or random addresses.
pub mod explain;
mod runner;
pub mod substitution;

use crate::{
    Workspace,
    dynamics::{Job, Simulation, diagnostic},
};
use explain::Explanation;
use millrace_diagnostics::Issue;
use millrace_diagnostics::dynamics::{Failure, Fault};
use millrace_experiments::{
    comparison::{Aggregation, Effect, Paired, Totals, Verdict},
    series,
};
use millrace_runtime::dynamics::{Commit, Progress, Run};
use millrace_source::SourceSpan;
use millrace_symbols::dynamics::{Kind, Realisation};
use runner::Runner;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub arm: String,
    pub changes: BTreeMap<String, Value>,
}

#[derive(Serialize)]
pub struct Change {
    pub path: String,
    pub baseline: Value,
    pub alternative: Value,
}

impl Policy {
    pub fn apply_to_job(self, job: Job, site: SourceSpan) -> Result<Job, Issue> {
        let invalid = |_| diagnostic(site, Fault::Type.into(), false);
        let manifest = serde_json::to_value(job).map_err(invalid)?;

        let (updated, _) = self.apply(manifest).map_err(|f| diagnostic(site, f.into(), false))?;

        serde_json::from_value(updated).map_err(invalid)
    }

    pub(crate) fn apply(self, mut manifest: Value) -> Result<(Value, Vec<Change>), Fault> {
        let mut changes = Vec::new();

        if self.arm.trim().is_empty() || self.changes.is_empty() {
            return Err(Fault::Missing);
        }

        for (path, alternative) in self.changes {
            if let Some(target) = path.strip_prefix("/economy/substitutions/") {
                if target.contains('/') || target.split('.').count() < 3 || !alternative.is_string() {
                    return Err(Fault::Access);
                }

                let terms = manifest
                    .get_mut("economy")
                    .and_then(Value::as_object_mut)
                    .ok_or(Fault::Missing)?;

                let choices = terms
                    .entry("substitutions")
                    .or_insert_with(|| Value::Object(Default::default()))
                    .as_object_mut()
                    .ok_or(Fault::Type)?;

                let previous = choices.insert(target.into(), alternative.clone()).unwrap_or_default();

                changes.push(Change { path, baseline: previous, alternative });
                continue;
            }

            if ![
                "/economy/services/",
                "/economy/parameters/",
                "/economy/clocks/",
                "/economy/provider/",
            ]
            .iter()
            .any(|prefix| path.starts_with(prefix))
            {
                return Err(Fault::Access);
            }

            let old = manifest.pointer_mut(&path).ok_or(Fault::Missing)?;

            if old.is_array() || old.is_object() || std::mem::discriminant(old) != std::mem::discriminant(&alternative)
            {
                return Err(Fault::Type);
            }

            changes.push(Change {
                path,
                baseline: old.clone(),
                alternative: alternative.clone(),
            });

            *old = alternative;
        }

        let label = manifest.pointer_mut("/economy/metrics/arm").ok_or(Fault::Missing)?;

        if *label == self.arm {
            return Err(Fault::Duplicate);
        }

        *label = Value::String(self.arm);

        Ok((manifest, changes))
    }
}

#[derive(Serialize)]
pub struct Metric {
    pub name: String,
    pub kind: Kind,
    pub aggregation: Aggregation,
    pub scale: u8,
    pub unit: Option<String>,
    pub effect: Option<Effect>,
}

#[derive(Serialize)]
pub struct Comparison {
    pub baseline: String,
    pub alternative: String,
    pub changes: Vec<Change>,
    pub realisation: Realisation,
    pub start: u64,
    pub through: u64,
    pub ticks_per_second: u32,
    pub period: u64,
    pub periods: u64,
    pub pairs: u64,
    pub verdict: Verdict,
    pub metrics: Vec<Metric>,
    pub explanation: Option<Explanation>,
}

struct Arm {
    manifest: Value,
    simulation: Simulation,
}

struct Context<'a> {
    workspace: &'a Workspace,
    module: &'a str,
    site: SourceSpan,
}

impl Context<'_> {
    fn error(&self, f: Fault) -> Issue {
        diagnostic(self.site, f.into(), false)
    }

    fn compile(&self, value: &Value, replicate: Option<u64>) -> Result<Simulation, Issue> {
        let mut job: Job = Job::deserialize(value).map_err(|_| self.error(Fault::Type))?;

        if let Some(id) = replicate {
            job.scenario.realisation.replicate = id;
        }

        self.workspace.simulation(self.module, job, self.site)
    }
}

impl Arm {
    fn new(cx: &Context, manifest: Value) -> Result<Self, Issue> {
        let simulation = cx.compile(&manifest, None)?;

        if simulation.series.is_none() || simulation.plan.trace {
            return Err(cx.error(Fault::Incompatible));
        }

        Ok(Self { manifest, simulation })
    }

    fn prepare(&mut self, cx: &Context, r: Realisation) -> Result<(), Issue> {
        let plan = &self.simulation.plan;

        if r != plan.realisation && plan.families.as_ref().is_some_and(|f| f.sampled) {
            self.simulation = cx.compile(&self.manifest, Some(r.replicate))?;
        }

        Ok(())
    }
}

// Only publish estimates and decision evidence when every arm succeeded.
struct Trial {
    paths: [runner::PathResult; 2],
    stats: Vec<Paired>,
    explanation: Option<Explanation>,
}

pub struct Experiment<'a> {
    cx: Context<'a>,
    arms: [Arm; 2],
    report: Comparison,
    paired: Vec<Paired>,
}

impl<'a> Experiment<'a> {
    pub fn new(
        workspace: &'a Workspace,
        module: &'a str,
        site: SourceSpan,
        manifest: Value,
        policy: Policy,
        through: Option<u64>,
    ) -> Result<Self, Issue> {
        let cx = Context { workspace, module, site };

        let (alternative, mut changes) = policy.apply(manifest.clone()).map_err(|f| {
            Issue::source(
                site,
                millrace_diagnostics::IssueKind::Dynamics(f, false),
                "changes → /economy/{services,parameters,clocks,provider}/…",
            )
        })?;

        let arms = [Arm::new(&cx, manifest)?, Arm::new(&cx, alternative)?];
        let a = &arms[0].simulation;
        let b = &arms[1].simulation;

        for change in &mut changes {
            if let Some(path) = change.path.strip_prefix("/economy/substitutions/") {
                let name = |sim: &Simulation| {
                    sim.model_names
                        .get(path)
                        .cloned()
                        .map(Value::String)
                        .ok_or_else(|| cx.error(Fault::Missing))
                };

                change.baseline = name(a)?;
                change.alternative = name(b)?;
            }
        }

        let grid = a.series.as_ref().unwrap();
        let other = b.series.as_ref().unwrap();
        let spec = grid.specification();
        let period = spec.period;
        let start = a.plan.start;
        let invalid = || Issue::period(site, start, period);
        let through = through.or_else(|| a.first_period_end()).ok_or_else(invalid)?;
        let duration = through.checked_sub(start).and_then(|n| n.checked_add(1)).ok_or_else(invalid)?;

        if period == 0 || !duration.is_multiple_of(period) || through > i64::MAX as u64 {
            return Err(invalid());
        }

        if a.units != b.units
            || grid.kinds() != other.kinds()
            || spec.requests.is_empty()
            || a.plan.realisation != b.plan.realisation
            || a.plan.start != b.plan.start
            || a.plan.hz != b.plan.hz
            || period != other.specification().period
        {
            return Err(cx.error(Fault::Incompatible));
        }

        let scales = workspace.unit_scales(&a.units);
        let mut metrics = Vec::new();

        for (i, request) in spec.requests.iter().enumerate() {
            if other.specification().requests[i].name != request.name {
                return Err(cx.error(Fault::Incompatible));
            }

            let kind = grid.kinds()[i];

            let (mut unit, scale) = match kind {
                Kind::Price { unit, .. } | Kind::Money(unit) => {
                    let id = unit as usize;

                    (
                        Some(a.units.get(id).ok_or_else(|| cx.error(Fault::Type))?.clone()),
                        scales[id].ok_or_else(|| cx.error(Fault::Type))?,
                    )
                }
                Kind::Shares(asset) | Kind::LotSize(asset) => (
                    Some(a.units.get(asset as usize).ok_or_else(|| cx.error(Fault::Type))?.clone()),
                    0,
                ),
                Kind::Int => (None, 0),
                _ => return Err(cx.error(Fault::Type)),
            };

            if let Kind::Price { asset, .. } = kind {
                let asset = a.units.get(asset as usize).ok_or_else(|| cx.error(Fault::Type))?;

                unit = Some(format!("{}/{asset}", unit.unwrap()));
            }

            let aggregation = Aggregation::for_source(request.source).map_err(|f| cx.error(f))?;

            metrics.push(Metric {
                name: request.name.clone(),
                kind,
                aggregation,
                scale,
                unit,
                effect: None,
            });
        }

        let paired = vec![Paired::default(); metrics.len()];

        let report = Comparison {
            baseline: spec.arm.clone(),
            alternative: other.specification().arm.clone(),
            changes,
            realisation: a.plan.realisation,
            start,
            through,
            ticks_per_second: a.plan.hz,
            period,
            periods: duration / period,
            explanation: None,
            pairs: 0,
            metrics,
            verdict: Verdict::Inconclusive,
        };

        Ok(Self { cx, arms, report, paired })
    }

    pub fn explain_first(&mut self) {
        if self.report.pairs == 0 {
            self.report.explanation = Some(Explanation {
                replicate: self.report.realisation.replicate,
                differences: Vec::new(),
            });
        }
    }

    pub fn next_pair(&mut self) -> Result<(), Issue> {
        let trial = self.stage()?;

        self.commit(trial);

        Ok(())
    }

    fn commit(&mut self, trial: Trial) {
        self.paired = trial.stats;

        if trial.explanation.is_some() {
            self.report.explanation = trial.explanation;
        }

        self.report.pairs += 1;
    }

    fn stage(&mut self) -> Result<Trial, Issue> {
        let rep = &mut self.report;
        let mut r = rep.realisation;

        r.replicate = r
            .replicate
            .checked_add(rep.pairs)
            .ok_or_else(|| self.cx.error(Fault::Exhausted))?;

        let error = |f| diagnostic(self.cx.site, f, true);

        for arm in &mut self.arms {
            arm.prepare(&self.cx, r)?;
        }

        let build = |i: usize| {
            Runner::new(&self.arms[i].simulation, r, rep.metrics.iter().map(|m| m.aggregation).collect()).map_err(error)
        };

        let mut explanation = rep
            .explanation
            .as_ref()
            .filter(|_| rep.pairs == 0)
            .map(|log| Explanation { replicate: log.replicate, differences: Vec::new() });

        let (left, right) = if let Some(log) = &mut explanation {
            runner::explain(build(0)?, build(1)?, rep.through, log).map_err(error)?
        } else {
            (
                build(0)?.finish(rep.through).map_err(error)?,
                build(1)?.finish(rep.through).map_err(error)?,
            )
        };

        let mut next = self.paired.clone();

        for ((stat, a), b) in next
            .iter_mut()
            .zip(left.totals.values.iter().copied())
            .zip(right.totals.values.iter().copied())
        {
            if let (Some(a), Some(b)) = (a, b) {
                stat.observe(a, b).map_err(error)?;
            }
        }

        Ok(Trial { paths: [left, right], stats: next, explanation })
    }

    pub fn finish(mut self) -> Comparison {
        let mut different = false;
        let mut missing = self.report.pairs == 0;

        for (metric, stat) in self.report.metrics.iter_mut().zip(self.paired) {
            metric.effect = stat.effect();
            missing |= metric.effect.is_none_or(|e| e.pairs != self.report.pairs);
            different |= metric.effect.is_some_and(|e| e.unchanged != e.pairs);
        }

        self.report.verdict = if different {
            Verdict::Different
        } else if missing {
            Verdict::Inconclusive
        } else {
            Verdict::Identical
        };

        self.report
    }
}
