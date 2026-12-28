//! Fit one declared training partition without running unrelated study cases.
use super::hex;
use super::{Issue, IssueKind, Monitor, Phase, Result, Workspace};
use crate::{dataset, presentation::findings::Report};
use millrace::estimation::{Historical, ResultSet, Series};
use millrace_host::empirical::Training;
use millrace_messages::Label;
use millrace_results::{Cell::*, table};
use serde_json::json;
use std::io::Write;

impl super::Projection<'_> {
    pub(super) fn estimate(
        self,
        workspace: &Workspace,
        out: &mut impl Write,
        progress: &mut Monitor,
        ui: &Report,
    ) -> Result<()> {
        let missing = || Issue::new(self.study.site, IssueKind::Missing);

        let (selection, column) = self.target.rsplit_once('.').ok_or_else(missing)?;

        let (selected, training, tick) = self.training(selection)?;

        let stop = || false;
        let series = training.series(column, &stop)?;

        progress.phase(out, Phase::Running, self.target)?;

        let invalid = || Issue::new(selected.site, IssueKind::Domain);
        let estimate = series.log_returns().map_err(|_| invalid())?;
        let fit = estimate.result.fit;

        let summary = json!({
            "study":self.name, "target":self.target, "method":estimate.method,
            "ticks_per_second":selected.source.frequency.hz(), "known_at":tick, "start":selected.start, "end":selected.end,
            "column_type":crate::presentation::data::ty(&estimate.source.ty), "snapshot_sha256":hex(&estimate.source.snapshot),
            "policy_sha256":hex(&estimate.source.selection.policy),
            "sources":dataset::sources(workspace),
            "observations":estimate.evaluations,"increments":fit.increments,
            "elapsed_seconds":fit.elapsed_seconds,"log_likelihood":fit.log_likelihood,
            "log_drift_per_second":fit.drift,"volatility_per_sqrt_second":fit.volatility,
            "inverse_information":[[fit.variance[0],0.0],[0.0,fit.variance[1]]],
        });

        let options = &ui.options.dataset;

        if let Some(path) = &options.destination {
            progress.phase(out, Phase::Saving, &path.to_string_lossy())?;
            save(options, &training, &series, &estimate, invalid(), summary.clone())?;
        }

        progress.pause();

        ui.render(out, &summary, |mut out| {
            ui.title(&mut out, Label::HistoricalFit, self.target, Label::Completed)?;
            writeln!(out)?;

            ui.fields(
                &mut out,
                &[
                    (Label::Method, estimate.method.into()),
                    (Label::FitWindow, format!("[{}, {})", selected.start, selected.end)),
                    (Label::KnownAt, tick.to_string()),
                    (Label::Observations, estimate.evaluations.to_string()),
                    (Label::LogDrift, format!("{:.9e}", fit.drift)),
                    (Label::LogVolatility, format!("{:.9e}", fit.volatility)),
                    (Label::LogLikelihood, format!("{:.9}", fit.log_likelihood)),
                ],
            )?;

            ui.section(&mut out, Label::FitUncertainty)?;

            ui.fields(
                &mut out,
                &[
                    (Label::LogDrift, format!("{:.9e}", fit.variance[0].sqrt())),
                    (Label::LogVolatility, format!("{:.9e}", fit.variance[1].sqrt())),
                ],
            )
        })?;

        Ok(())
    }
}

fn save(
    options: &dataset::Options,
    training: &Training<'_>,
    series: &Series,
    estimate: &ResultSet<Historical>,
    invalid: Issue,
    summary: serde_json::Value,
) -> Result<()> {
    let schemas = vec![
        table!("estimates","Gaussian log increments per second", [fit_id], [], fit_id: U64, observations: U64, elapsed_seconds: F64, log_drift: F64, volatility: F64, log_likelihood: F64),
        table!("covariance","Inverse expected information for log drift and volatility in that order", [fit_id, row_index, column_index], ["estimates"], fit_id: U64, row_index: U64, column_index: U64, value: F64),
        membership_schema(),
        table!("innovations","Irregular historical log increments", [fit_id, end_tick], ["estimates"], fit_id: U64, end_tick: U64, seconds: F64, log_return: F64, standardized: F64),
    ];

    let Some(mut output) = options.open(schemas, vec![])? else {
        return Ok(());
    };

    let fit = estimate.result.fit;
    let data = &mut output.data;

    data.push(
        0,
        &[
            U64(0),
            U64(estimate.evaluations as u64),
            F64(fit.elapsed_seconds),
            F64(fit.drift),
            F64(fit.volatility),
            F64(fit.log_likelihood),
        ],
    )?;

    for (i, &v) in fit.variance.iter().enumerate() {
        for j in 0..2 {
            data.push(
                1,
                &[
                    U64(0),
                    U64(i as u64),
                    U64(j as u64),
                    F64(if i == j {
                        v
                    } else {
                        0.
                    }),
                ],
            )?;
        }
    }

    membership(data, 2, training, series, &invalid)?;

    if data.selected(3) {
        for item in series.innovations(estimate).map_err(|_| invalid.clone())? {
            let item = item.map_err(|_| invalid.clone())?;

            data.push(
                3,
                &[
                    U64(0),
                    U64(item.end),
                    F64(item.seconds),
                    F64(item.log_return),
                    F64(item.standardized),
                ],
            )?;
        }
    }

    options.finish(output, "study", "estimated", summary)
}

pub(super) fn membership_schema() -> millrace_results::Schema {
    table!("members","Exact observation coefficients in event order", [fit_id, tick], ["estimates"], fit_id: U64, tick: U64, sequence: U64, revision: U64, available: U64, numerator: I64, denominator: I64)
}

pub(super) fn membership(
    data: &mut millrace_export::Dataset,
    index: usize,
    training: &Training<'_>,
    series: &Series,
    invalid: &Issue,
) -> Result<()> {
    if data.selected(index) {
        let mut facts = training.members()?;

        for (tick, value) in series.points() {
            let fact = facts
                .next()
                .filter(|fact| fact.key.event == tick)
                .ok_or_else(|| invalid.clone())?;

            data.push(
                index,
                &[
                    U64(0),
                    U64(tick),
                    U64(fact.key.sequence),
                    U64(fact.revision.into()),
                    U64(fact.available.tick),
                    I64(value.numerator()),
                    I64(value.denominator()),
                ],
            )?;
        }

        if facts.next().is_some() {
            return Err(invalid.clone().into());
        }
    }

    Ok(())
}
