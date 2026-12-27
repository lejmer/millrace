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
use millrace_messages::Label as L;
use serde::Serialize;
use serde_json::{Value, json};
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
}

pub(super) fn run(
    w: &mut Workspace,
    input: &Path,
    opts: Pairing,
    ui: &Report,
    progress: &mut Monitor,
    out: &mut impl Write,
) -> Result<ResultSet> {
    let file = clean(&input.to_string_lossy());

    progress.phase(out, Phase::Compiling, &file)?;
    load(w, [input])?;

    let module = entry(w);
    let site = w.source(0).unwrap().span(0..0).unwrap();
    let path = opts.manifest.unwrap_or_else(|| input.with_extension("json"));
    let policy = opts.against.unwrap();
    let bytes = std::fs::read(&path).map_err(Problem::file(&path))?;
    let overlay = std::fs::read(&policy).map_err(Problem::file(&policy))?;
    let mut manifest: Value = serde_json::from_slice(&bytes).map_err(|e| Problem::file(&path)(e.into()))?;
    let policy: Policy = serde_json::from_slice(&overlay).map_err(|e| Problem::file(&policy)(e.into()))?;

    if let Some(first) = opts.first_replicate {
        *manifest
            .pointer_mut("/scenario/realisation/replicate")
            .ok_or_else(|| diagnostic(site, Fault::Missing.into(), false))? = json!(first);
    }

    progress.phase(out, Phase::Preparing, &module)?;

    let mut experiment = Experiment::new(w, &module, site, manifest, policy, opts.through)?;

    progress.phase(out, Phase::Comparing, &module)?;

    let total = opts.replicates.get();

    for completed in 1..=total {
        experiment.next_pair()?;
        progress.update(out, Count::Cases { completed, total: Some(total) })?;
    }

    let result = ResultSet {
        v: VERSION,
        sources: dataset::sources(w),
        manifest_sha256: dataset::digest(&bytes),
        policy_sha256: dataset::digest(&overlay),
        comparison: experiment.finish(),
    };

    if let Some(dest) = &ui.options.dataset.destination {
        progress.phase(out, Phase::Saving, &clean(&dest.to_string_lossy()))?;
        dataset::compare::paired(&ui.options.dataset, &result.comparison, json!(&result))?;
    }

    Ok(result)
}

fn number(n: f64, scale: u8, signed: bool) -> String {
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
                format!("{} … {}", r.realisation.replicate, r.realisation.replicate + (r.pairs - 1)),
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
            vec![
                clean(c.path.trim_start_matches("/economy/")),
                c.baseline.to_string(),
                c.alternative.to_string(),
            ]
        })
        .collect::<Vec<_>>();

    ui.table(out, &[L::ManifestSetting, L::Baseline, L::Alternative], &changes)?;

    let mut missing = false;
    let mut hidden = 0;

    for (mode, label) in [
        (Aggregation::Sum, L::Totals),
        (Aggregation::Close, L::Closing),
    ] {
        let mut rows = Vec::new();

        for m in r.metrics.iter().filter(|m| m.aggregation == mode) {
            if ui.options.verbose == 0 && m.effect.is_some_and(|e| e.unchanged == r.pairs) {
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

            if ui.options.verbose > 0 {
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

            if ui.options.verbose > 0 {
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
