//! Terminal and structured summaries share one immutable calibration.
mod tables;

use super::{Issue, IssueKind, Monitor, Phase, Projection, Result, Workspace, hex};
use super::{Problem, publish, revision};
use crate::{dataset, presentation::findings::Report};
use millrace::calibration::{Evaluation, Search};
use millrace_host::empirical::pricing::Paths;
use millrace_host::empirical::pricing::{Simulation, Valuation};
use millrace_messages::Label as L;
use millrace_numerics::statistics::{Failure, nonlinear::Active};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    path::Path,
};

pub(super) struct Options<'a> {
    pub module: &'a str,
    pub terms: &'a str,
    pub samples: u64,
    pub seed: u64,
    pub rates: Option<&'a str>,
    pub rate_model: Option<&'a str>,
    pub pause_after: Option<u64>,
    pub resume: Option<&'a Path>,
    pub save: Option<&'a Path>,
}

fn failure(f: Failure) -> &'static str {
    match f {
        Failure::Cancelled => "cancelled",
        Failure::InvalidSettings => "invalid_settings",
        Failure::NonFinite => "non_finite",
        Failure::Budget(_) => "budget",
        Failure::Resolution => "resolution",
        Failure::NonIdentifiable => "non_identifiable",
        Failure::Insufficient => "insufficient",
    }
}

fn bound(a: Active) -> &'static str {
    match a {
        Active::Interior => "interior",
        Active::Lower => "lower",
        Active::Upper => "upper",
    }
}

struct Summary {
    label: L,
    family: &'static str,
    starts: String,
    loss: Option<f64>,
    inside: usize,
    count: usize,
    rms: Option<f64>,
    details: Value,
}

fn summarize<const N: usize>(
    family: &'static str,
    label: L,
    parameters: [&str; N],
    search: Search<N>,
    fit: &Evaluation<N>,
) -> Summary {
    let count = fit.validation.len();
    let inside = fit.validation.iter().filter(|r| r.inside).count();

    let rms = (count > 0)
        .then(|| fit.validation.iter().fold(0.0f64, |norm, row| norm.hypot(row.scaled)) / (count as f64).sqrt());

    let loss = fit.best.as_ref().map(|x| x.fit.sum_squares);

    let mut trials = Vec::with_capacity(fit.trials.len());

    for trial in &fit.trials {
        let initial = trial.initial.as_slice();

        let data = match &trial.outcome {
            Ok(fit) => {
                let information = fit
                    .inverse_information
                    .as_ref()
                    .map(|matrix| matrix.iter().map(|row| row.as_slice()).collect::<Vec<_>>());

                json!({
                    "initial": initial,
                    "parameters": fit.parameters.as_slice(),
                    "evaluations": fit.evaluations,
                    "active": fit.active.map(bound).as_slice(),
                    "loss": fit.sum_squares,
                    "gradient": fit.projected_gradient,
                    "condition": fit.condition,
                    "inverse_information": information,
                })
            }
            Err(e) => json!({
                "initial": initial,
                "failure": failure(e.failure),
                "evaluations": e.evaluations,
            }),
        };

        trials.push(data);
    }

    let selected = fit.best.as_ref().map(|winner| {
        let scale = fit
            .validation
            .iter()
            .try_fold(0_f64, |max, r| Some(max.max(r.local_scale?)))
            .filter(|_| count != 0);

        json!({
            "max_validation_local_scale":scale,
            "initial":winner.initial.as_slice(),"parameters":winner.fit.parameters.as_slice(),
            "training_loss":loss,"training":winner.residuals.len(),
            "validation":count,"inside":inside,"scaled_rms":rms,
        })
    });

    let details = json!({
        "family":family,"parameter_names":parameters.as_slice(),
        "bounds":search.settings.bounds.map(|b|[b.lower,b.upper]).as_slice(),
        "tolerance":search.settings.tolerance,"budget":search.settings.evaluations,
        "trials":trials,"selected":selected,
    });

    let converged = fit.trials.iter().filter(|trial| trial.outcome.is_ok()).count();
    let starts = format!("{converged}/{}", fit.trials.len());

    Summary {
        label,
        family,
        starts,
        loss,
        inside,
        count,
        rms,
        details,
    }
}

fn summaries(v: &Valuation) -> [Summary; 3] {
    let c = &v.comparison;

    [
        summarize("diffusion", L::PricingControl, ["sigma"], c.design.control, &c.control),
        summarize("regime", L::PricingRegime, ["base", "high"], c.design.regime, &c.regime),
        summarize("jump", L::Jump, ["sigma", "loss"], c.design.jump, &c.jump),
    ]
}

fn paired(pair: &Simulation) -> Value {
    let r = &pair.report;

    json!({
        "family":pair.family,"sequence":pair.sequence,"zero_rate":r.experiment.market.rate,
        "analytic_control":r.analytic[0],"analytic_alternative":r.analytic[1],
        "control":r.baseline.mean,"control_error":r.baseline.standard_error,
        "alternative":r.alternative.mean,"alternative_error":r.alternative.standard_error,
        "difference":r.difference.mean,"standard_error":r.difference.standard_error,
    })
}

impl Projection<'_> {
    pub(super) fn calibrate(
        self,
        workspace: &Workspace,
        out: &mut impl Write,
        progress: &mut Monitor,
        ui: &Report,
        config: Options,
    ) -> Result<()> {
        let (partition, training, tick) = self.training(self.target)?;

        progress.phase(out, Phase::Running, self.target)?;

        let rates = config.rates.map(|name| self.training(name)).transpose()?;

        let valuation = training.calibrate_market(
            workspace,
            config.module,
            config.terms,
            rates.as_ref().map(|(_, strip, _)| strip),
            &|| false,
        )?;

        let rate_volatility = config
            .rate_model
            .map(|id| valuation.rate_model(workspace, config.module, id))
            .transpose()?;

        drop(rates);

        drop(training);

        progress.phase(out, Phase::Comparing, self.target)?;

        let resume = if let Some(path) = config.resume {
            progress.phase(out, Phase::Restoring, &path.to_string_lossy())?;

            let max = valuation
                .withheld
                .len()
                .saturating_mul(3 * millrace::pricing::Run::CHECKPOINT_BYTES);

            let mut bytes = Vec::new();

            std::fs::File::open(path)
                .and_then(|file| file.take(max as u64 + 1).read_to_end(&mut bytes))
                .map_err(Problem::file(path))?;

            Some(bytes)
        } else {
            None
        };

        let paths = Paths {
            samples: config.samples,
            seed: config.seed,
            rate_volatility,
        };

        let (pairs, paused) = paths
            .run(
                &valuation,
                revision(workspace, self.name),
                resume.as_deref(),
                config.pause_after,
                &|| false,
            )
            .map_err(|e| Issue::new(partition.site, IssueKind::Dynamics(e, true)))?;

        if let (Some(path), Some(n)) = (config.save, config.pause_after) {
            progress.phase(out, Phase::Saving, &path.to_string_lossy())?;
            publish(path, |file| file.write_all(&paused)).map_err(Problem::file(path))?;
            progress.pause();

            let data = json!({"status":"paused","completed":n,"paths":config.samples,"checkpoint_sha256":dataset::digest(&paused)});

            ui.render(out, &data, |mut out| {
                ui.title(&mut out, L::Calibration, self.target, L::Paused)?;
                writeln!(out)?;

                ui.fields(
                    &mut out,
                    &[
                        (L::PairedPaths, format!("{n}/{}", config.samples)),
                        (L::Saved, path.display().to_string()),
                    ],
                )
            })?;

            return Ok(());
        }

        let results = summaries(&valuation);
        let complete = results.iter().all(|r| r.loss.is_some());

        let status = if complete {
            "calibrated"
        } else {
            "incomplete"
        };

        let event = valuation.comparison.design.event;
        let market = valuation.market;

        let millrace_symbols::Type::Number(_, measure) = &valuation.price else {
            return Err(Issue::new(partition.site, IssueKind::TypeMismatch).into());
        };

        let unit = crate::presentation::quantity::unit(ui.locale, measure, false);
        let factor = 10f64.powi(-(measure.scale().unwrap_or_default() as i32));

        let display = |n: f64| {
            let v = n * factor;

            if v != 0. && v.abs() < 0.0001 {
                format!("{v:.4e}")
            } else {
                format!("{v:.5}")
            }
        };

        let mut metadata = json!({
            "study":self.name,"target":self.target,"terms":config.terms,"status":status,
            "known_at":tick,"event_tick":partition.start,"withheld":valuation.withheld,
            "snapshot_sha256":hex(&valuation.snapshot),"policy_sha256":hex(&valuation.policy),
            "sources":dataset::sources(workspace),"price_type":crate::presentation::data::ty(&valuation.price),
            "spot":market.spot,"rate":market.rate,"yield_rate":market.yield_rate,
            "numeraire":"cash","year_seconds":31536000,"event_years":event.years,"probability":event.probability,
            "weight":"inverse_half_spread","paths":config.samples,"seed":config.seed,"coupling":"common",
            "models":results.iter().map(|r|&r.details).collect::<Vec<_>>(),
        });

        if let Some(curve) = &valuation.curve {
            metadata["rate"] = Value::Null;

            metadata["forwards"] = json!({
                "target":config.rates,"snapshot_sha256":hex(&curve.fingerprint),
                "policy_sha256":hex(&curve.sample().policy),"segments":curve.segments().len(),
                "model":config.rate_model,"volatility":rate_volatility,
            });
        }

        let options = &ui.options.dataset;

        if let Some(path) = &options.destination {
            progress.phase(out, Phase::Saving, &path.to_string_lossy())?;
            tables::save(options, &valuation, &pairs, status, metadata.clone())?;
        }

        progress.pause();

        let mut summary = metadata;

        summary["paired"] = Value::Array(pairs.iter().map(paired).collect());

        ui.render(out, &summary, |mut out| {
            ui.title(
                &mut out,
                L::Calibration,
                self.target,
                if complete {
                    L::Completed
                } else {
                    L::FitIncomplete
                },
            )?;

            writeln!(out)?;

            let mut fields = vec![
                (L::KnownAt, tick.to_string()),
                (L::Unit, unit),
                (L::PairedPaths, config.samples.to_string()),
                (L::Seed, config.seed.to_string()),
            ];

            if let Some(target) = config.rates {
                fields.push((L::ForwardStrip, target.to_string()));
            }

            if let Some(volatility) = rate_volatility {
                fields.push((L::RateVolatility, volatility.to_string()));
            }

            ui.fields(&mut out, &fields)?;

            ui.section(&mut out, L::Results)?;

            let rows = results
                .iter()
                .map(|r| {
                    let mut row = vec![ui.label(r.label), r.starts.clone()];

                    if let (Some(loss), Some(rms)) = (r.loss, r.rms) {
                        row.extend([
                            format!("{loss:.5}"),
                            format!("{}/{}", r.inside, r.count),
                            format!("{rms:.5}"),
                        ]);
                    } else {
                        row.extend([ui.label(L::NoFit), "—".into(), "—".into()]);
                    }

                    row
                })
                .collect::<Vec<_>>();

            ui.table(
                &mut out,
                &[
                    L::Model,
                    L::ConvergedStarts,
                    L::TrainingLoss,
                    L::ValidationSpread,
                    L::ValidationRms,
                ],
                &rows,
            )?;

            if !pairs.is_empty() {
                ui.section(
                    &mut out,
                    if rate_volatility.is_some() {
                        L::RateComparison
                    } else {
                        L::PricingComparison
                    },
                )?;

                let rows = pairs
                    .iter()
                    .map(|p| {
                        let r = &p.report;
                        let model = results.iter().find(|row| row.family == p.family).unwrap();

                        vec![
                            ui.label(model.label),
                            p.sequence.to_string(),
                            display(r.analytic[1] - r.analytic[0]),
                            display(r.difference.mean),
                            display(r.difference.standard_error),
                        ]
                    })
                    .collect::<Vec<_>>();

                ui.table(
                    &mut out,
                    &[
                        L::Model,
                        L::SequenceKey,
                        L::ExactPriceDifference,
                        L::EstimatedDifference,
                        L::PairedError,
                    ],
                    &rows,
                )?;
            }

            Ok(())
        })?;

        Ok(())
    }
}
