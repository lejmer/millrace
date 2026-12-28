use super::{Issue, IssueKind, Monitor, Phase, Projection, Result, Workspace, hex};
use crate::{dataset, presentation::findings::Report};
use millrace::forecast;
use millrace_messages::Label as L;
use millrace_results::{Cell::*, table};
use serde_json::{Value, json};
use std::io::Write;

pub(super) struct Options<'a> {
    pub module: &'a str,
    pub partition: &'a str,
    pub schedule: &'a str,
}

impl Projection<'_> {
    pub(super) fn forecast(
        self,
        workspace: &Workspace,
        out: &mut impl Write,
        progress: &mut Monitor,
        ui: &Report,
        config: Options,
    ) -> Result<()> {
        let missing = || Issue::new(self.study.site, IssueKind::Missing);

        let (selection, column) = self.target.rsplit_once('.').ok_or_else(missing)?;

        let (selected, training, tick) = self.training(selection)?;

        let outcomes = self
            .study
            .samples
            .get(&selected.sample)
            .and_then(|sample| sample.get(config.partition))
            .ok_or_else(missing)?;

        progress.phase(out, Phase::Testing, config.partition)?;

        let result = training.forecast(workspace, config.module, config.schedule, column, outcomes, &|| false)?;

        drop(training);

        let summary = result.summary();
        let source = &result.estimate.source;
        let fit = result.estimate.result.fit;
        let complete = summary.scored == result.cases.len();

        let status = if complete {
            "scored"
        } else {
            "incomplete"
        };

        let mut metadata = json!({
            "study":self.name,
            "target":self.target,
            "outcomes":config.partition,
            "purpose":result.purpose.name(),
            "schedule":config.schedule,
            "status":status,
            "method":result.estimate.method,
            "known_at":tick,
            "scored_at":result.scored_at.tick,
            "snapshot_sha256":hex(&source.snapshot),
            "policy_sha256":hex(&source.selection.policy),
            "sources":dataset::sources(workspace),
            "training_window":[selected.start,selected.end],
            "outcome_window":[result.outcomes.start,result.outcomes.end],
            "scheduled":result.cases.len(),
            "refits":result.folds.len(),
            "scored":summary.scored,
            "missing_anchor":summary.missing_anchor,
            "missing_outcome":summary.missing_outcome,
            "misses":summary.misses,
            "mean_squared_error":summary.mean_squared_error,
            "persistence_mean_squared_error":summary.persistence_mean_squared_error,
        });

        let seed = json!({
            "observations":result.estimate.evaluations,
            "log_drift_per_second":fit.drift,
            "volatility_per_sqrt_second":fit.volatility,
        });

        if result.folds.is_empty() {
            for field in [
                "observations",
                "log_drift_per_second",
                "volatility_per_sqrt_second",
            ] {
                metadata[field] = seed[field].clone();
            }
        } else {
            metadata["seed_fit"] = seed;
        }

        let options = &ui.options.dataset;

        if let Some(path) = &options.destination {
            progress.phase(out, Phase::Saving, &path.to_string_lossy())?;
            save(options, &result, status, metadata.clone())?;
        }

        progress.pause();

        ui.render(out, &metadata, |mut out| {
            let metric = |v: Option<f64>| v.map_or_else(|| ui.label(L::Unavailable), |x| format!("{x:.8e}"));

            ui.title(
                &mut out,
                L::Forecast,
                config.partition,
                if complete {
                    L::Completed
                } else {
                    L::PartialCoverage
                },
            )?;

            writeln!(out)?;

            ui.fields(
                &mut out,
                &[
                    (L::KnownAt, tick.to_string()),
                    (L::ForecastRefits, result.folds.len().to_string()),
                    (L::ScoreTime, result.scored_at.tick.to_string()),
                    (L::ScoredCases, format!("{}/{}", summary.scored, result.cases.len())),
                    (L::MissingAnchors, summary.missing_anchor.to_string()),
                    (L::MissingOutcomes, summary.missing_outcome.to_string()),
                ],
            )?;

            ui.section(&mut out, L::Results)?;

            ui.fields(
                &mut out,
                &[
                    (L::ForecastError, metric(summary.mean_squared_error)),
                    (L::PersistenceError, metric(summary.persistence_mean_squared_error)),
                    (L::ForecastMisses, summary.misses.to_string()),
                ],
            )
        })?;

        Ok(())
    }
}

fn save(options: &dataset::Options, result: &forecast::Report, status: &str, metadata: Value) -> Result<()> {
    let mut schemas = vec![
        table!("forecasts","Scheduled conditional mean log returns and one-sigma components",
            [ordinal],[],ordinal:U64,decision:U64,anchor:U64,outcome:U64,anchor_sequence:U64 true,
            anchor_revision:U64 true,available:U64 true,seconds:F64 true,expected:F64 true,
            process_error:F64 true,drift_error:F64 true),
        table!("scores","Outcomes known at scoring time and squared log-return errors",
            [ordinal],["forecasts"],ordinal:U64,sequence:U64,revision:U64,available:U64,
            observed:F64,squared_error:F64,persistence_error:F64),
    ];

    if !result.folds.is_empty() {
        schemas.push(table!("folds","Realised training windows and point-in-time fits",
            [ordinal],["forecasts"],ordinal:U64,start:U64,end_exclusive:U64,known_at:U64,
            observations:U64,log_drift:F64,volatility:F64,drift_variance:F64,volatility_variance:F64));
    }

    let Some(mut output) = options.open(schemas, vec![])? else {
        return Ok(());
    };

    for (i, case) in result.cases.iter().enumerate() {
        let id = U64(i as u64);
        let h = case.horizon;
        let p = case.prediction;

        output.data.push(
            0,
            &[
                id,
                U64(h.decision.tick),
                U64(h.anchor),
                U64(h.target),
                p.map_or(Null, |v| U64(v.anchor.key.sequence)),
                p.map_or(Null, |v| U64(v.anchor.revision.into())),
                p.map_or(Null, |v| U64(v.available.tick)),
                p.map_or(Null, |v| F64(v.seconds)),
                p.map_or(Null, |v| F64(v.expected_log_return)),
                p.map_or(Null, |v| F64(v.process_error)),
                p.map_or(Null, |v| F64(v.drift_error)),
            ],
        )?;

        if let Some(fold) = result.folds.get(i) {
            output.data.push(
                2,
                &[
                    id,
                    U64(fold.window.start),
                    U64(fold.window.end),
                    U64(fold.known_at.tick),
                    U64(fold.fit.increments as u64 + 1),
                    F64(fold.fit.drift),
                    F64(fold.fit.volatility),
                    F64(fold.fit.variance[0]),
                    F64(fold.fit.variance[1]),
                ],
            )?;
        }

        if let Some(score) = case.score {
            output.data.push(
                1,
                &[
                    id,
                    U64(score.outcome.key.sequence),
                    U64(score.outcome.revision.into()),
                    U64(score.available.tick),
                    F64(score.observed),
                    F64(score.squared_error),
                    F64(score.persistence_error),
                ],
            )?;
        }
    }

    options.finish(output, "study", status, metadata)
}
