use super::{Report, clean};
use millrace::inference::{
    Content, Rule,
    empirical::{Failure, Improvement, Score, exposure::Disclosure},
};
use millrace_frontend::research::{Report as Research, Status};
use millrace_messages::Label as L;
use std::{
    io::{self, Write},
    path::Path,
};

pub(super) fn catalogue(out: &mut impl Write, ui: &Report, name: &str, rows: &[&Rule]) -> io::Result<()> {
    ui.title(out, L::Research, name, L::Assumptions)?;
    writeln!(out)?;
    ui.fields(out, &[(L::Assumptions, rows.len().to_string())])?;

    for r in rows {
        rule(out, ui, r, true)?;
    }

    Ok(())
}

fn content(r: &Rule) -> String {
    let value = match r.value {
        Content::Integer(n) => n.to_string(),
        Content::Boolean(v) => v.to_string(),
        Content::Expression { .. } => r
            .statement
            .lines()
            .filter(|l| !l.trim_start().starts_with('@'))
            .collect::<Vec<_>>()
            .join(" "),
        Content::Unresolved => "—".to_owned(),
    };

    clean(value.trim())
}

fn rule(out: &mut impl Write, ui: &Report, r: &Rule, details: bool) -> io::Result<()> {
    let p = ui.layout.paint;
    let value = content(r);

    if details {
        writeln!(out)?;
    }

    writeln!(out, "    {}  {}", p.name(clean(&r.id)), p.value(value))?;

    if details {
        ui.fields(
            out,
            &[
                (L::Revision, r.revision.to_string()),
                (L::Origin, clean(&r.origin)),
                (L::Rationale, clean(&r.rationale)),
                (L::Available, r.available.to_string()),
            ],
        )?;
    }

    Ok(())
}

fn rejected(out: &mut impl Write, ui: &Report, why: Failure) -> io::Result<()> {
    let (label, t) = match why {
        Failure::Schema => (L::DataSchema, None),
        Failure::Dependence => (L::DataDependence, None),
        Failure::Empty => (L::DataEmpty, None),
        Failure::Missing(t) => (L::DataMissing, Some(t)),
        Failure::Revision(t) => (L::DataRevision, Some(t)),
        Failure::Future(t) => (L::DataFuture, Some(t)),
        Failure::Range(t) => (L::DataRange, Some(t)),
    };

    ui.section(out, L::Empirical)?;
    ui.verdict(out, None, label)?;

    if let Some(t) = t {
        ui.fields(out, &[(L::Tick, t.to_string())])?;
    }

    Ok(())
}

fn score(out: &mut impl Write, ui: &Report, r: &Research, s: &Score) -> io::Result<()> {
    let n = s.holdout.len();
    let accuracy = |misses| format!("{} / {n}  ({:.2}%)", n - misses, 100.0 * (n - misses) as f64 / n as f64);

    ui.section(out, L::Empirical)?;

    ui.fields(
        out,
        &[
            (L::Observations, n.to_string()),
            (L::Prediction, accuracy(s.misses)),
            (L::Majority, accuracy(s.null_misses)),
            (L::Improvement, format!("{:+.2} pp", 100. * s.gain)),
            (L::Excluded, s.excluded.len().to_string()),
        ],
    )?;

    ui.section(out, L::Statistical)?;

    let disclosure = match r.disclosure {
        Disclosure::Registered => L::Registered,
        Disclosure::Untracked => L::Untracked,
        Disclosure::Reused => L::Reused,
    };

    let mut stats = vec![
        (L::Disclosure, ui.label(disclosure)),
        (L::ConfidenceAlpha, r.alpha.to_string()),
        (L::Family, s.family.to_string()),
    ];

    if let Some(margin) = r.equivalence_margin {
        stats.push((L::LossMargin, margin.to_string()));
    }

    if !r.planned_looks.is_empty() {
        stats.push((L::Looks, format!("{} / {}", s.looks.len(), r.planned_looks.len())));
    }

    if let Some(size) = s.effective_sample_size {
        let condition = if s.independent_blocks.is_some() {
            L::Blocks
        } else {
            L::Independent
        };

        stats.extend([
            (L::EffectiveSize, format!("{size:.2}")),
            (L::Conditions, ui.label(condition)),
        ]);
    }

    if ui.options.feedback.verbose > 0 {
        stats.extend([
            (L::Method, r.score_method.into()),
            (L::Radius, s.radius.map_or_else(|| "—".into(), |x| x.to_string())),
            (L::Vintage, clean(r.vintage.as_deref().unwrap_or("—"))),
        ]);
    }

    ui.fields(out, &stats)?;

    match s.improvement() {
        Improvement::Supported if r.disclosure == Disclosure::Untracked => {
            ui.verdict(out, None, L::ConditionalGain)?;
        }
        Improvement::Supported => ui.verdict(out, Some(true), L::Supported)?,
        Improvement::Insufficient => ui.verdict(out, None, L::Insufficient)?,
        Improvement::DescriptiveOnly => ui.verdict(out, None, L::Descriptive)?,
    }

    if let Some(supported) = r.equivalent_loss {
        if supported {
            ui.verdict(out, Some(true), L::EquivalentLoss)?;
        } else {
            ui.verdict(out, None, L::UncertainLoss)?;
        }
    }

    if let Some(miss) = s.first_miss() {
        ui.section(out, L::Counterexample)?;

        ui.fields(
            out,
            &[
                (L::Decision, miss.decision.to_string()),
                (
                    L::Input,
                    format!(
                        "{} = {}",
                        clean(&r.input),
                        miss.feature.value.map_or_else(|| "—".into(), |x| x.to_string())
                    ),
                ),
                (L::Predicted, miss.predicted.to_string()),
                (L::Observed, miss.observed.to_string()),
            ],
        )?;
    }

    Ok(())
}

pub(super) fn write(out: &mut impl Write, ui: &Report, r: &Research, emit: Option<&Path>) -> io::Result<()> {
    let status = match r.status {
        Status::Incomplete => L::Partial,
        Status::NoMatch => L::NoMatch,
        Status::SimulationOnly => L::SimulationOnly,
        Status::RejectedData(_) => L::DataRejected,
        Status::Evaluated(_) => L::Evaluated,
    };

    ui.title(out, L::Research, &r.model, status)?;

    let operator = |high| {
        if high {
            ">="
        } else {
            "<"
        }
    };

    if let Some(rule) = r.selected {
        let p = ui.layout.paint;

        ui.section(out, L::Relationship)?;

        writeln!(
            out,
            "    {} {} {} {} {}",
            p.name(clean(&r.output)),
            p.symbol("="),
            p.name(clean(&r.input)),
            p.symbol(operator(rule.high)),
            p.value(rule.cut)
        )?;

        ui.verdict(out, Some(true), L::VerifiedDomain)?;
    }

    let domain = if r.domain.len() <= 10 {
        format!(
            "{} ∈ {{{}}}",
            r.input,
            r.domain.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
        )
    } else {
        format!("{}  ({} … {})", r.domain.len(), r.domain[0], r.domain.last().unwrap())
    };

    ui.section(out, L::Model)?;

    ui.fields(
        out,
        &[
            (L::Domain, domain),
            (L::Candidates, r.ranked.len().to_string()),
        ],
    )?;

    if let Some(path) = emit.filter(|_| r.source.is_some()) {
        ui.fields(out, &[(L::Saved, clean(&path.to_string_lossy()))])?;
    }

    if ui.options.feedback.verbose > 0 {
        ui.section(out, L::Candidates)?;

        let rows: Vec<_> = r
            .ranked
            .iter()
            .take(20)
            .map(|c| {
                vec![
                    format!("{} {} {}", r.input, operator(c.mechanism.high), c.mechanism.cut),
                    c.errors.to_string(),
                ]
            })
            .collect();

        ui.table(out, &[L::Prediction, L::Misses], &rows)?;

        if r.ranked.len() > rows.len() {
            ui.layout.hint(out, 2, ui.label(L::CandidatePreview))?;
        }
    }

    match &r.status {
        Status::Evaluated(s) => score(out, ui, r, s)?,
        Status::RejectedData(reason) => rejected(out, ui, *reason)?,
        _ => {}
    }

    if !ui.options.feedback.quiet {
        if !r.assumptions.is_empty() {
            ui.section(out, L::Assumptions)?;

            if ui.options.feedback.verbose > 0 {
                for row in &r.assumptions {
                    rule(out, ui, row, true)?;
                }
            } else {
                let rows: Vec<_> = r.assumptions.iter().map(|r| vec![clean(&r.id), content(r)]).collect();

                ui.table(out, &[L::Name, L::Value], &rows)?;
            }
        }

        ui.layout.hint(out, 2, ui.label(L::MechanismOnly))?;
    }

    Ok(())
}
