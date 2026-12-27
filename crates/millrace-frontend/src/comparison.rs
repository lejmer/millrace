//! Paired evaluation over one source snapshot. Policy edits can change
//! parameters or services, never the measuring instrument or random addresses.
use crate::{
    Workspace,
    dynamics::{Job, Simulation, diagnostic},
};
use millrace::{
    comparison::{Aggregation, Effect, Paired, Totals, Verdict},
    dynamics::{Commit, Failure, Fault, Kind, Progress, Realisation, Run},
    series,
};
use millrace_diagnostics::Issue;
use millrace_source::SourceSpan;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Deserialize)]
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
    fn apply(self, mut manifest: Value) -> Result<(Value, Vec<Change>), Fault> {
        let mut changes = Vec::new();

        if self.arm.trim().is_empty() || self.changes.is_empty() {
            return Err(Fault::Missing);
        }

        for (path, alternative) in self.changes {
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
        let mut job: Job = serde_json::from_value(value.clone()).map_err(|_| self.error(Fault::Type))?;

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

fn evaluate(sim: &Simulation, r: Realisation, end: u64, modes: Vec<Aggregation>) -> Result<Totals, Failure> {
    let grid = sim.series.as_ref().ok_or(Fault::Missing)?;
    let mut vm = sim.prepare()?;
    let _archive;
    let mut run = Run::replicate(&sim.plan, &[], r)?;

    if !sim.plan.market.venues.is_empty() {
        let dir = tempfile::tempdir().map_err(|_| Fault::TradeArchive)?;

        run.archive_trades(&dir.path().join("trades"))
            .map_err(|_| Fault::TradeArchive)?;

        _archive = dir;
    }

    let mut stream = grid.stream(&run, false)?;
    let mut batch = Commit::new(grid.envelopes());
    let mut totals = Totals::new(modes);

    for _ in 0..sim.plan.work_limit {
        let step = run.step_into(end, &mut vm, &mut batch)?;

        stream
            .observe(&run, step, &batch, &mut |s| totals.record(s))
            .map_err(|e| match e {
                series::Error::Invalid(f) | series::Error::Sink(f) => f,
            })?;

        if step == Progress::Complete {
            run.sync_trades().map_err(|_| Fault::TradeArchive)?;

            return Ok(totals);
        }
    }

    Err(Fault::Exhausted.into())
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

        let (alternative, changes) = policy.apply(manifest.clone()).map_err(|f| cx.error(f))?;

        let arms = [Arm::new(&cx, manifest)?, Arm::new(&cx, alternative)?];
        let a = &arms[0].simulation;
        let b = &arms[1].simulation;
        let grid = a.series.as_ref().unwrap();
        let other = b.series.as_ref().unwrap();
        let spec = grid.specification();
        let period = spec.period;
        let start = a.plan.start;
        let invalid = || cx.error(Fault::InvalidTime);
        let through = through.unwrap_or(start.checked_add(period).and_then(|v| v.checked_sub(1)).ok_or_else(invalid)?);
        let duration = through.checked_sub(start).and_then(|n| n.checked_add(1)).ok_or_else(invalid)?;

        if period == 0 || !duration.is_multiple_of(period) || through > 1 << 62 {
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
                Kind::Shares(asset) | Kind::LotSize(asset) => (a.units.get(asset as usize).cloned(), 0),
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
            pairs: 0,
            metrics,
            verdict: Verdict::Inconclusive,
        };

        Ok(Self { cx, arms, report, paired })
    }

    pub fn next_pair(&mut self) -> Result<(), Issue> {
        let rep = &mut self.report;
        let mut r = rep.realisation;

        r.replicate = r
            .replicate
            .checked_add(rep.pairs)
            .ok_or_else(|| self.cx.error(Fault::Exhausted))?;

        let error = |f| diagnostic(self.cx.site, f, true);

        let trial = |arm: &mut Arm| -> Result<_, Issue> {
            arm.prepare(&self.cx, r)?;

            evaluate(
                &arm.simulation,
                r,
                rep.through,
                rep.metrics.iter().map(|m| m.aggregation).collect(),
            )
            .map_err(error)
        };

        let left = trial(&mut self.arms[0])?;
        let right = trial(&mut self.arms[1])?;
        let mut next = self.paired.clone();

        for ((stat, a), b) in next.iter_mut().zip(left.values).zip(right.values) {
            if let (Some(a), Some(b)) = (a, b) {
                stat.observe(a, b).map_err(error)?;
            }
        }

        self.paired = next;
        rep.pairs += 1;

        Ok(())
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
