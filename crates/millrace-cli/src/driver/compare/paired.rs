use super::{Monitor, Phase, Problem, Report, Result, VERSION, clean};
use crate::{
    command::Pairing,
    dataset,
    driver::{Workspace, entry, load},
    presentation::Count,
};
use millrace::{
    comparison::{Aggregation, Verdict},
    dynamics::Fault,
};
use millrace_frontend::{
    comparison::{Comparison, Experiment, Policy},
    dynamics::diagnostic,
};
use millrace_host::empirical::bundle::{Replay, write_project};
use millrace_messages::Label as L;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::{self, Write},
    path::Path,
};

#[derive(Serialize)]
pub(super) struct ResultSet {
    v: u32,
    sources: Value,
    manifest_sha256: String,
    policy_sha256: String,
    pub comparison: Comparison,
    pub audit: Option<millrace_frontend::comparison::substitution::Audit>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Invocation {
    module: String,
    manifest: Value,
    policy: Policy,
    through: Option<u64>,
    manifest_sha256: String,
    policy_sha256: String,
    explain: bool,
    replicates: std::num::NonZeroUsize,
    substitute: Option<String>,
    tolerance: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive<T> {
    invocation: T,
    expected: [u8; 32],
}

impl ResultSet {
    fn fingerprint(&mut self) -> io::Result<[u8; 32]> {
        // Elapsed time is measured afresh. Keep both work counts, peak
        // pending counts, tolerances and every effect in the comparison.
        let timing = self.audit.as_mut().map(|a| {
            (
                std::mem::take(&mut a.reference_cost.elapsed_ns),
                std::mem::take(&mut a.replacement_cost.elapsed_ns),
            )
        });

        let mut digest = Sha256::new();
        let result = serde_json::to_writer(&mut digest, &self);

        if let Some((a, b)) = timing
            && let Some(audit) = &mut self.audit
        {
            audit.reference_cost.elapsed_ns = a;
            audit.replacement_cost.elapsed_ns = b;
        }

        result?;

        Ok(digest.finalize().into())
    }
}

fn resolve(w: &mut Workspace, input: &Path, name: Option<&str>, opts: Pairing) -> Result<Invocation> {
    load(w, [input])?;

    let mut module = entry(w);
    let site = w.source(0).unwrap().span(0..0).unwrap();

    let (mut manifest, policy, through, manifest_sha256, policy_sha256) = if let Some(name) = name {
        let missing = || diagnostic(site, Fault::Missing.into(), false);
        let run = w.deployment(&module, Some(name), site)?.ok_or_else(missing)?;

        let through = opts.horizon.deployment(&run)?;

        module = run.module;

        let policy = run.policy.ok_or_else(missing)?;

        let job_hash = dataset::digest(&serde_json::to_vec(&run.job).map_err(io::Error::other)?);
        let policy_hash = dataset::digest(&serde_json::to_vec(&policy).map_err(io::Error::other)?);
        let value = serde_json::to_value(run.job).map_err(io::Error::other)?;

        (value, policy, Some(through), job_hash, policy_hash)
    } else {
        let path = opts.manifest.unwrap_or_else(|| input.with_extension("json"));
        let policy = opts.against.unwrap();
        let bytes = std::fs::read(&path).map_err(Problem::file(&path))?;
        let overlay = std::fs::read(&policy).map_err(Problem::file(&policy))?;
        let manifest: Value = serde_json::from_slice(&bytes).map_err(|e| Problem::file(&path)(e.into()))?;
        let policy: Policy = serde_json::from_slice(&overlay).map_err(|e| Problem::file(&policy)(e.into()))?;
        let clock = &manifest["scenario"];
        let invalid = || diagnostic(site, Fault::InvalidTime.into(), false);
        let start = clock["start"].as_u64().ok_or_else(invalid)?;

        let hz = clock["ticks_per_second"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(invalid)?;

        let through = opts.horizon.external(start, hz)?;

        (manifest, policy, through, dataset::digest(&bytes), dataset::digest(&overlay))
    };

    if let Some(seed) = opts.seed {
        *manifest
            .pointer_mut("/scenario/realisation/seed")
            .ok_or_else(|| diagnostic(site, Fault::Missing.into(), false))? = json!(seed);
    }

    if let Some(first) = opts.first_replicate {
        *manifest
            .pointer_mut("/scenario/realisation/replicate")
            .ok_or_else(|| diagnostic(site, Fault::Missing.into(), false))? = json!(first);
    }

    Ok(Invocation {
        module,
        manifest,
        policy,
        through,
        manifest_sha256,
        policy_sha256,
        explain: opts.explain,
        replicates: opts.replicates.unwrap_or(std::num::NonZeroUsize::MIN),
        substitute: opts.substitute,
        tolerance: opts.tolerance,
    })
}

pub(super) fn run(
    w: &mut Workspace,
    input: &Path,
    name: Option<&str>,
    mut opts: Pairing,
    ui: &Report,
    progress: &mut Monitor,
    out: &mut impl Write,
) -> Result<ResultSet> {
    let file = clean(&input.to_string_lossy());

    progress.phase(out, Phase::Compiling, &file)?;

    let destination = opts.bundle.take();

    if let Some(path) = &destination {
        crate::driver::check_bundle_destination(path)?;
    }

    let (invocation, expected) = if input.extension().is_some_and(|ext| ext == "mrb") {
        let invalid = || Problem::file(input)(io::ErrorKind::InvalidInput.into());

        if destination.is_some()
            || opts.horizon.specified()
            || opts.replicates.is_some()
            || opts.seed.is_some()
            || opts.first_replicate.is_some()
            || opts.explain
            || opts.against.is_some()
            || opts.substitute.is_some()
        {
            return Err(invalid());
        }

        let file = std::fs::File::open(input).map_err(Problem::file(input))?;

        let (workspace, replay) =
            Replay::<Archive<Invocation>, _>::open(file, name.ok_or_else(invalid)?).map_err(Problem::file(input))?;

        let archive = replay.into_project().map_err(Problem::file(input))?;

        *w = workspace;

        (archive.invocation, Some(archive.expected))
    } else {
        (resolve(w, input, name, opts)?, None)
    };

    let capture = if let Some(path) = destination {
        let subject = name.unwrap_or(&invocation.policy.arm).to_owned();
        let value = serde_json::to_value(&invocation).map_err(io::Error::other)?;

        Some((path, subject, value))
    } else {
        None
    };

    let Invocation {
        module,
        manifest,
        policy,
        through,
        manifest_sha256,
        policy_sha256,
        explain,
        replicates,
        substitute,
        tolerance,
    } = invocation;

    let site = w.source(0).unwrap().span(0..0).unwrap();

    progress.phase(out, Phase::Preparing, &module)?;

    let mut experiment = Experiment::new(w, &module, site, manifest, policy, through)?;

    if explain {
        experiment.explain_first();
    }

    progress.phase(out, Phase::Comparing, &module)?;

    let total = replicates.get();

    let mut update = |completed| progress.update(out, Count::Cases { completed, total: Some(total) });

    let (comparison, audit) = if let Some(spec) = substitute {
        let mut assessment = super::substitution::prepare(experiment, &spec, &tolerance, site)?;

        for completed in 1..=total {
            assessment.next_pair()?;
            update(completed)?;
        }

        let (comparison, audit) = assessment.finish();

        (comparison, Some(audit))
    } else {
        for completed in 1..=total {
            experiment.next_pair()?;
            update(completed)?;
        }

        (experiment.finish(), None)
    };

    let mut result = ResultSet {
        v: VERSION,
        sources: dataset::sources(w),
        manifest_sha256,
        policy_sha256,
        comparison,
        audit,
    };

    if let Some(expected) = expected
        && expected != result.fingerprint()?
    {
        return Err(millrace_diagnostics::Issue::new(site, millrace_diagnostics::IssueKind::InputChanged).into());
    }

    if let Some((path, subject, invocation)) = capture {
        let archive = Archive { invocation, expected: result.fingerprint()? };

        progress.phase(out, Phase::Saving, &clean(&path.to_string_lossy()))?;

        super::publish(&path, |out| write_project(w, &subject, &archive, out, &|| false))
            .map_err(Problem::file(&path))?;
    }

    if let Some(dest) = &ui.options.dataset.destination {
        progress.phase(out, Phase::Saving, &clean(&dest.to_string_lossy()))?;
        dataset::compare::paired(&ui.options.dataset, &result.comparison, result.audit.as_ref(), json!(&result))?;
    }

    Ok(result)
}

pub(super) fn number(n: f64, scale: u8, signed: bool) -> String {
    let n = n / 10f64.powi(i32::from(scale));

    let sign = if signed && n > 0. {
        "+"
    } else {
        ""
    };

    if n != 0. && n.abs() < 0.0001 {
        return format!("{sign}{n:.4e}");
    }

    let s = format!("{n:.6}");

    format!("{sign}{}", s.trim_end_matches('0').trim_end_matches('.'))
}

pub(super) fn write(out: &mut impl Write, ui: &Report, r: &Comparison) -> io::Result<()> {
    let verdict = match r.verdict {
        Verdict::Identical => L::SameMeasures,
        Verdict::Different => L::Different,
        _ => L::Inconclusive,
    };

    ui.title(out, L::Paired, &format!("{} → {}", r.baseline, r.alternative), verdict)?;
    writeln!(out)?;

    ui.fields(
        out,
        &[
            (L::Seed, r.realisation.seed.to_string()),
            (L::Group, r.realisation.group.to_string()),
            (
                L::Replicate,
                if r.pairs == 1 {
                    r.realisation.replicate.to_string()
                } else {
                    format!("{} … {}", r.realisation.replicate, r.realisation.replicate + (r.pairs - 1))
                },
            ),
            (L::Clock, r.ticks_per_second.to_string()),
            (
                L::RunLength,
                crate::presentation::quantity::run_length(r.start, r.through, r.ticks_per_second),
            ),
            (L::Through, r.through.to_string()),
            (L::Periods, r.periods.to_string()),
            (L::Pairs, r.pairs.to_string()),
        ],
    )?;

    ui.section(out, L::Intervention)?;

    let changes = r
        .changes
        .iter()
        .map(|c| {
            if let Some(path) = c.path.strip_prefix("/economy/substitutions/") {
                return vec![
                    clean(path),
                    clean(c.baseline.as_str().unwrap_or("—")),
                    clean(c.alternative.as_str().unwrap_or("—")),
                ];
            }

            vec![
                clean(c.path.trim_start_matches("/economy/")),
                c.baseline.to_string(),
                c.alternative.to_string(),
            ]
        })
        .collect::<Vec<_>>();

    ui.table(out, &[L::ManifestSetting, L::Baseline, L::Alternative], &changes)?;

    if let Some(log) = &r.explanation {
        explanation(out, ui, log)?;
    }

    let mut missing = false;
    let mut hidden = 0;

    for (mode, label) in [
        (Aggregation::Sum, L::Totals),
        (Aggregation::Close, L::Closing),
    ] {
        let mut rows = Vec::new();

        for m in r.metrics.iter().filter(|m| m.aggregation == mode) {
            if ui.options.feedback.verbose == 0 && m.effect.is_some_and(|e| e.unchanged == r.pairs) {
                hidden += 1;
                continue;
            }

            let mut row = vec![clean(&m.name), clean(m.unit.as_deref().unwrap_or(""))];
            let n = m.effect.map_or(0, |e| e.pairs);

            missing |= n != r.pairs;

            let show = |v: Option<f64>, sign| v.map_or_else(|| "—".into(), |x| number(x, m.scale, sign));

            row.extend([
                show(m.effect.map(|e| e.baseline), false),
                show(m.effect.map(|e| e.alternative), false),
                show(m.effect.map(|e| e.difference), true),
            ]);

            if r.pairs > 1 {
                row.push(show(m.effect.and_then(|e| e.standard_error), false));
            }

            row.push(n.to_string());

            if ui.options.feedback.verbose > 0 {
                row.push(m.effect.map_or(0, |e| e.unchanged).to_string());
            }

            rows.push(row);
        }

        if !rows.is_empty() {
            let mut labels = vec![L::Metric, L::Unit, L::Baseline, L::Alternative, L::Change];

            if r.pairs > 1 {
                labels.push(L::PairedSe);
            }

            labels.push(L::Pairs);

            if ui.options.feedback.verbose > 0 {
                labels.push(L::Unchanged);
            }

            ui.section(out, label)?;
            ui.table(out, &labels, &rows)?;
        }
    }

    if hidden > 0 {
        ui.layout.hint(out, 2, format!("{hidden}  {}", ui.label(L::UnchangedMetrics)))?;
    }

    if missing {
        ui.layout.hint(out, 2, ui.label(L::NoReading))?;
    }

    ui.layout.hint(
        out,
        2,
        ui.label(if r.pairs > 1 {
            L::Matched
        } else {
            L::SinglePair
        }),
    )?;

    Ok(())
}

use millrace::market::{Decision, Endpoint};
use millrace_frontend::comparison::explain::{Action, Explanation, Fact};

fn action(ui: &Report, fact: Option<&Fact>) -> String {
    let Some(fact) = fact else {
        return ui.label(L::Absent);
    };

    let status = |ok| {
        ui.label(if ok {
            L::Accepted
        } else {
            L::Rejected
        })
    };

    match &fact.action {
        Action::Service(s) => {
            let name = match s.endpoint {
                Endpoint::Borrow(_) => L::Loan,
                Endpoint::Hire(_) => L::Hire,
                Endpoint::Purchase(_) => L::Purchase,
                Endpoint::RepayAvailable(_) => L::Repay,
                Endpoint::Default(_) => L::Defaulted,
                Endpoint::Recover(_) => L::Recover,
                Endpoint::WriteOff(_) => L::WriteOff,
                Endpoint::Ioc(_) => L::Order,
                _ => L::Service,
            };

            format!(
                "{} · {} · {} {}",
                ui.label(name),
                status(s.accepted),
                ui.label(L::Amount),
                s.amount
            )
        }
        Action::Payment { amount, accepted, .. } => format!("{} · {amount}", status(*accepted)),
        Action::Settlement => ui.label(L::Settled),
        Action::Deferred => ui.label(L::Deferred),
        Action::Fill => ui.label(L::Filled),
        Action::Solution { values, .. } => format!(
            "{} {}",
            ui.label(L::Solution),
            values.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
        ),
        Action::Market(d) => match d {
            Decision::Order { quantity, limit, refusal, .. } => {
                format!("{} {quantity} @ {limit}", status(refusal.is_none()))
            }
            Decision::Mark { price, .. } => format!("{} {price}", ui.label(L::Mark)),
            Decision::Move { quantity, accepted, .. } => format!("{} {quantity}", status(*accepted)),
            Decision::Supply { delta, accepted, .. } => format!("{} {delta}", status(*accepted)),
            Decision::Contract { balance, accepted, .. } => format!("{} {balance}", status(*accepted)),
            Decision::Shortfall { missing, .. } => format!("{} {missing}", ui.label(L::Shortfall)),
            Decision::Withdrawal { accepted, .. } => format!("{} · {}", ui.label(L::Withdraw), status(*accepted)),
            Decision::Conversion { amount, received, .. } => format!("{} {amount}", status(received.is_some())),
            _ => ui.label(L::Prevented),
        },
    }
}

fn explanation(out: &mut impl Write, ui: &Report, log: &Explanation) -> io::Result<()> {
    let time = |t: millrace::dynamics::Time| format!("{} / {}", t.tick, t.batch);

    ui.section(out, L::Divergence)?;

    let Some(first) = log.differences.first() else {
        ui.fields(out, &[(L::Replicate, log.replicate.to_string())])?;

        return ui.verdict(out, None, L::NoDivergence);
    };

    let mut fields = vec![
        (L::Replicate, log.replicate.to_string()),
        (L::TickBatch, time(first.at)),
        (L::Route, clean(&first.route)),
    ];

    for (arm, f) in [
        (L::Baseline, &first.baseline),
        (L::Alternative, &first.alternative),
    ] {
        fields.push((arm, action(ui, f.as_ref())));

        if let Some(parent) = f.as_ref().and_then(|f| f.parent.as_ref()) {
            fields.push((L::SentBy, format!("{}  ·  {}", clean(&parent.route), time(parent.at))));
        }
    }

    ui.fields(out, &fields)?;

    if log.differences.len() > 1 {
        ui.section(out, L::LaterDecisions)?;

        let rows: Vec<_> = log
            .differences
            .iter()
            .skip(1)
            .take(if ui.options.feedback.verbose > 0 {
                7
            } else {
                3
            })
            .map(|d| {
                vec![
                    clean(&d.route),
                    time(d.at),
                    action(ui, d.baseline.as_ref()),
                    action(ui, d.alternative.as_ref()),
                ]
            })
            .collect();

        ui.table(out, &[L::Route, L::TickBatch, L::Baseline, L::Alternative], &rows)?;

        if log.differences.len() > 4 && ui.options.feedback.verbose == 0 {
            ui.layout.hint(out, 2, ui.label(L::Preview))?;
        } else if log.differences.len() == 8 {
            ui.layout.hint(out, 2, ui.label(L::DecisionLimit))?;
        }
    }

    ui.layout.hint(out, 2, ui.label(L::DecisionUnits))?;

    ui.layout.hint(out, 2, ui.label(L::ObservedOnly))
}
