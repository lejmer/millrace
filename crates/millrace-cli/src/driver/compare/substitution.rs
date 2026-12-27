use super::{Report, Result, clean, paired::number};
use millrace::{
    comparison::{
        Verdict,
        accuracy::{Limit, Tolerance},
    },
    dynamics::Fault,
};
use millrace_frontend::{
    comparison::{
        Experiment,
        substitution::{Assessment, Audit},
    },
    dynamics::diagnostic,
};
use millrace_messages::Label as L;
use millrace_source::SourceSpan;
use std::{
    collections::BTreeMap,
    io::{self, Write},
};

pub(super) fn prepare<'a>(
    experiment: Experiment<'a>,
    spec: &str,
    limits: &[String],
    site: SourceSpan,
) -> Result<Assessment<'a>> {
    let invalid = || millrace_diagnostics::Issue::tolerance(site);

    let (role, model) = spec
        .split_once('=')
        .ok_or_else(|| diagnostic(site, Fault::Incompatible.into(), false))?;

    let mut tolerances = BTreeMap::new();
    let parse = |s: &str| s.parse::<f64>().map_err(|_| invalid());

    for text in limits {
        let (name, bounds) = text.split_once('=').ok_or_else(invalid)?;

        let (base, effect) = bounds.split_once(',').ok_or_else(invalid)?;

        let baseline = if let Some(n) = base.strip_suffix('%') {
            Limit::Percent(parse(n)?)
        } else {
            Limit::Absolute(parse(base)?)
        };

        let tolerance = Tolerance { baseline, response: parse(effect)? };

        if !tolerance.valid() || tolerances.insert(name.to_owned(), tolerance).is_some() {
            return Err(invalid().into());
        }
    }

    Ok(experiment.substitute(role.to_owned(), model.to_owned(), tolerances)?)
}

fn verdict(v: Verdict) -> L {
    match v {
        Verdict::Different => L::Outside,
        Verdict::Equivalent => L::Within,
        _ => L::Inconclusive,
    }
}

pub(super) fn write(out: &mut impl Write, ui: &Report, a: &Audit) -> io::Result<()> {
    ui.section(out, L::Substitution)?;

    ui.fields(
        out,
        &[
            (L::Model, format!("{} → {}", clean(&a.role), clean(&a.replacement))),
            (L::Result, ui.label(verdict(a.verdict))),
        ],
    )?;

    let restricted = a.checks.iter().any(|c| c.tolerance.is_some());

    for (i, check) in a.checks.iter().enumerate() {
        if !restricted && i == 12 && ui.options.feedback.verbose == 0 {
            ui.layout.hint(out, 2, ui.label(L::SubsetOnly))?;
            break;
        }

        if restricted && check.tolerance.is_none() && ui.options.feedback.verbose == 0 {
            continue;
        }

        let name = clean(&check.name);
        let unit = clean(check.unit.as_deref().unwrap_or(""));

        writeln!(out, "\n    {}  {}", ui.layout.paint.name(name), ui.layout.paint.symbol(unit))?;

        let mut rows = Vec::new();

        for (label, estimate) in [(L::Baseline, check.baseline), (L::Response, check.response)] {
            let mut row = vec![ui.label(label)];
            let display = |n: Option<f64>, signed| n.map_or_else(|| "—".into(), |x| number(x, check.scale, signed));

            row.extend([
                display(estimate.map(|v| v.baseline), false),
                display(estimate.map(|v| v.alternative), false),
                display(estimate.map(|v| v.difference), true),
                display(estimate.and_then(|v| v.standard_error), false),
            ]);

            let bound = check.tolerance.map(|t| {
                if matches!(label, L::Baseline) {
                    match t.baseline {
                        Limit::Absolute(x) => x.to_string(),
                        Limit::Percent(x) => format!("{x}%"),
                    }
                } else {
                    t.response.to_string()
                }
            });

            row.push(bound.unwrap_or_else(|| "—".into()));
            row.push(estimate.map_or(0, |e| e.pairs).to_string());
            rows.push(row);
        }

        ui.table(
            out,
            &[
                L::Metric,
                L::Reference,
                L::Replacement,
                L::ErrorValue,
                L::PairedSe,
                L::Limit,
                L::Pairs,
            ],
            &rows,
        )?;

        if check.tolerance.is_some() {
            ui.verdict(
                out,
                match check.verdict {
                    Verdict::Equivalent => Some(true),
                    Verdict::Different => Some(false),
                    _ => None,
                },
                verdict(check.verdict),
            )?;
        }
    }

    if restricted && a.checks.iter().any(|c| c.tolerance.is_none()) && ui.options.feedback.verbose == 0 {
        ui.layout.hint(out, 2, ui.label(L::Restricted))?;
    }

    ui.section(out, L::Costs)?;

    let rows = [
        (L::Reference, &a.reference_cost),
        (L::Replacement, &a.replacement_cost),
    ]
    .map(|(label, c)| {
        vec![
            ui.label(label),
            c.transitions.to_string(),
            c.peak_pending.to_string(),
            format!("{:.3}", c.elapsed_ns as f64 / 1e6),
        ]
    });

    ui.table(out, &[L::Model, L::Transitions, L::PeakPending, L::Elapsed], &rows)?;

    ui.layout.hint(
        out,
        2,
        ui.label(if restricted {
            L::MeasuredOnly
        } else {
            L::NoTolerance
        }),
    )
}
