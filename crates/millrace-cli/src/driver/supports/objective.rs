use super::{Issue, IssueKind, Monitor, Phase, Projection, Result, Workspace, estimate, hex};
use crate::{dataset, presentation::findings::Report};
use millrace_messages::Label as L;
use millrace_results::{Cell::*, table};
use serde_json::json;
use std::io::Write;

impl Projection<'_> {
    pub(super) fn objective(
        self,
        w: &Workspace,
        module: &str,
        name: &str,
        out: &mut impl Write,
        progress: &mut Monitor,
        ui: &Report,
    ) -> Result<()> {
        let (selection, column) = self
            .target
            .rsplit_once('.')
            .ok_or_else(|| Issue::new(self.study.site, IssueKind::Missing))?;

        let (selected, training, tick) = self.training(selection)?;

        progress.phase(out, Phase::Running, name)?;

        let (result, series) = training.minimize(w, module, name, column, 100_000_000, &|| false)?;

        let identity = &result.estimate.source;
        let settings = result.settings;
        let fit = result.estimate.result;

        let active = if fit.parameter == settings.lower {
            "lower"
        } else if fit.parameter == settings.upper {
            "upper"
        } else {
            "interior"
        };

        let summary = json!({
            "study":self.name,"target":self.target,"objective":name,
            "method":result.estimate.method,"observations":result.observations,
            "known_at":tick,"ticks_per_second":selected.source.frequency.hz(),
            "start":selected.start,"end":selected.end,
            "column_type":crate::presentation::data::ty(&identity.ty),
            "snapshot_sha256":hex(&identity.snapshot),"policy_sha256":hex(&identity.selection.policy),
            "sources":dataset::sources(w),
            "parameter_type":crate::presentation::data::ty(&result.parameter),
            "parameter":fit.parameter,"loss":fit.loss,"bracket_width":fit.width,
            "lower":settings.lower,"upper":settings.upper,"tolerance":settings.tolerance,"active":active,
            "evaluations":fit.evaluations,"limit":settings.evaluations,"vm_work":result.work,
        });

        let options = &ui.options.dataset;

        if let Some(path) = &options.destination {
            progress.phase(out, Phase::Saving, &path.to_string_lossy())?;

            let schemas = vec![
                table!("estimates","Scalar loss minimization in parameter storage units",[fit_id],[],
                    fit_id:U64,parameter:F64,loss:F64,lower:F64,upper:F64,active:Utf8,bracket_width:F64,evaluations:U64),
                estimate::membership_schema(),
            ];

            if let Some(mut output) = options.open(schemas, vec![])? {
                output.data.push(
                    0,
                    &[
                        U64(0),
                        F64(fit.parameter),
                        F64(fit.loss),
                        F64(settings.lower),
                        F64(settings.upper),
                        Text(active),
                        F64(fit.width),
                        U64(fit.evaluations as u64),
                    ],
                )?;

                estimate::membership(
                    &mut output.data,
                    1,
                    &training,
                    &series,
                    &Issue::new(selected.site, IssueKind::Domain),
                )?;

                options.finish(output, "study", "estimated", summary.clone())?;
            }
        }

        progress.pause();

        ui.render(out, &summary, |mut out| {
            ui.title(&mut out, L::HistoricalFit, self.target, L::Completed)?;
            writeln!(out)?;

            ui.fields(
                &mut out,
                &[
                    (L::FitObjective, name.into()),
                    (L::KnownAt, tick.to_string()),
                    (L::Observations, result.observations.to_string()),
                    (L::FitCoefficient, format!("{:.12}", fit.parameter)),
                    (L::TrainingLoss, format!("{:.9e}", fit.loss)),
                    (L::FitWidth, format!("{:.6e}", fit.width)),
                    (L::FitTrials, format!("{} / {}", fit.evaluations, settings.evaluations)),
                ],
            )
        })?;

        Ok(())
    }
}
