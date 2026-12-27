//! Drive committed transitions. The horizon is never shortened to report
//! progress or to pause between same-tick batches.
use super::{Command, Problem, Result, Workspace, entry, load, paths, publish};
use crate::{
    presentation::{Count, Monitor, Phase},
    report::Renderer,
    simulation::Report,
};
use millrace::dynamics::{Failure, Fault, Progress, Run, Time};
use millrace_frontend::dynamics::{Job, diagnostic};
use std::io::Write;

pub(super) fn execute(w: &mut Workspace, cmd: Command, out: &mut impl Write, renderer: &Renderer) -> Result<()> {
    let Command::Simulate {
        input,
        manifest,
        experiment,
        emit_job,
        replicate,
        seed,
        through,
        pause_after,
        resume,
        trade_archive,
        save,
        presentation,
    } = cmd
    else {
        unreachable!()
    };

    let dataset = &presentation.dataset;
    let mut progress = Monitor::new(&presentation, renderer.locale, renderer.color, renderer.format);
    let entry_file = input.file.clone();
    let name = manifest.as_ref().unwrap_or(&entry_file).to_string_lossy();

    progress.start(out, "simulate", &name)?;

    progress.run(out, |progress, mut out| {
        progress.phase(&mut out, Phase::Compiling, &input.file.to_string_lossy())?;
        load(w, paths(input))?;

        let site = w.parse(0, &|| false).unwrap().unwrap().tree.roots().next().unwrap().span();
        let mut module = entry(w);

        progress.phase(&mut out, Phase::Binding, &module)?;

        let source = if manifest.is_none() {
            w.deployment(&module, experiment.as_deref(), site)?
        } else {
            None
        };

        let from_source = source.is_some();
        let site = source.as_ref().map_or(site, |run| run.site);
        let invalid = || diagnostic(site, Fault::InvalidTime.into(), false);
        let mut job_hash = None;

        let (mut job, through, manifest) = if let Some(run) = source {
            module = run.module;

            let end = through.unwrap_or(run.through);

            if end > run.through {
                return Err(invalid().into());
            }

            let job = match run.policy {
                Some(policy) => policy.apply_to_job(run.job, run.site)?,
                None => run.job,
            };

            (job, end, entry_file.clone())
        } else {
            let path = manifest.clone().unwrap_or_else(|| entry_file.with_extension("json"));
            let bytes = std::fs::read(&path).map_err(Problem::file(&path))?;
            let job: Job = serde_json::from_slice(&bytes).map_err(|e| Problem::file(&path)(e.into()))?;

            if dataset.destination.is_some() && seed.is_none() && replicate.is_none() && emit_job.is_none() {
                job_hash = Some(crate::dataset::digest(&bytes));
            }

            (job, through.ok_or_else(invalid)?, path)
        };

        if let Some(id) = replicate {
            job.scenario.realisation.replicate = id;
        }

        if let Some(value) = seed {
            job.scenario.realisation.seed = value;
        }

        let encoded = if emit_job.is_some() || (dataset.destination.is_some() && job_hash.is_none()) {
            let bytes = serde_json::to_vec(&job).map_err(std::io::Error::other)?;

            job_hash = Some(crate::dataset::digest(&bytes));

            Some(bytes)
        } else {
            None
        };

        progress.phase(&mut out, Phase::Preparing, &name)?;

        let sim = w.simulation(&module, job, site)?;

        if let (Some(path), Some(bytes)) = (emit_job, encoded.as_deref()) {
            publish(&path, |f| f.write_all(bytes)).map_err(Problem::file(&path))?;
        }

        drop(encoded);

        let error = |f| diagnostic(site, f, true);

        if trade_archive.is_some() && sim.plan.trace {
            return Err(error(Fault::ArchiveRetention.into()).into());
        }

        let mut machines = sim.prepare().map_err(|f| error(f.into()))?;

        let mut output = if dataset.destination.is_some() {
            let mut defaults = millrace::results::defaults(&sim.plan);

            if sim.series.is_some() {
                defaults.push("series".into());
            }

            dataset.open(millrace::results::schemas(), defaults)?
        } else {
            None
        };

        let mut batch = output.as_ref().map(|o| millrace::results::capture(&o.data));

        if let Some(grid) = &sim.series {
            let c = batch.get_or_insert_with(|| millrace::dynamics::Commit::new(false));

            if grid.envelopes() {
                c.include_deliveries();
            }
        }

        let mut restored_hash = None;

        let mut series = None;

        let mut run = if let Some(path) = &resume {
            progress.phase(&mut out, Phase::Restoring, &path.to_string_lossy())?;

            let bytes = std::fs::read(path).map_err(Problem::file(path))?;

            if output.is_some() {
                restored_hash = Some(crate::dataset::digest(&bytes));
            }

            let restore = |image: &[u8]| match &trade_archive {
                Some(root) => Run::restore_archived(&sim.plan, image, root),
                None => Run::restore(&sim.plan, image),
            };

            if let Some(grid) = &sim.series {
                grid.restore(&bytes, restore).map(|(r, reducer)| {
                    series = Some(reducer);

                    r
                })
            } else {
                restore(&bytes)
            }
        } else if let Some(c) = &mut batch {
            Run::new_with_commit(&sim.plan, c)
        } else {
            Run::new(&sim.plan)
        }
        .map_err(error)?;

        if resume.is_none() {
            series = sim
                .series
                .as_ref()
                .map(|p| p.stream(&run, false))
                .transpose()
                .map_err(|f| error(f.into()))?;
        }

        if resume.is_none()
            && let Some(root) = &trade_archive
        {
            run.archive_trades(root).map_err(Problem::file(root))?;

            // A failed first invocation must itself have a recoverable cut.
            let origin = root.join("start.mrc");

            let bytes = series
                .as_ref()
                .map_or_else(|| run.checkpoint(), |s| s.checkpoint(&run))
                .map_err(|f| error(f.into()))?;

            publish(&origin, |file| file.write_all(&bytes)).map_err(Problem::file(&origin))?;
        }

        let after_sequence = resume.as_ref().map(|_| run.sequence());

        if let (Some(o), Some(c)) = (&mut output, &batch) {
            millrace::results::committed(&mut o.data, &run, c)?;
        }

        let restored = resume
            .as_deref()
            .map(|path| (path, run.tick(), run.last_batch().filter(|at| at.tick == run.tick())));

        let target = match pause_after.as_slice() {
            [tick, batch] => Some(Time::new(
                *tick,
                u32::try_from(*batch).map_err(|_| error(Fault::InvalidTime.into()))?,
            )),
            _ => None,
        };

        progress.phase(&mut out, Phase::Running, &module)?;

        let interrupted = |fault, run: &Run<'_>| {
            let time = run
                .last_batch()
                .filter(|at| at.tick == run.tick())
                .unwrap_or(Time::new(run.tick(), 0));

            error(Failure {
                time,
                sequence: run.sequence(),
                ..Failure::from(fault)
            })
        };

        if output.as_ref().is_none_or(|o| !millrace::results::includes_series(&o.data))
            && let Some(s) = &mut series
        {
            s.summary_only();
        }

        let mut last = vec![None; sim.series.as_ref().map_or(0, |p| p.kinds().len())];

        let invalid = |e| match e {
            millrace::series::Error::Invalid(f) => Problem::from(error(f.into())),
            millrace::series::Error::Sink(io) => Problem::from(io),
        };

        let mut complete = false;

        for i in 1..=sim.plan.work_limit {
            let step = if let Some(c) = &mut batch {
                run.step_into(through, &mut machines, c)
            } else {
                run.step(through, &mut machines)
            }
            .map_err(|f| diagnostic(machines.site.unwrap_or(site), f, true))?;

            if let (Some(o), Some(c)) = (&mut output, &batch) {
                millrace::results::committed(&mut o.data, &run, c)?;
            }

            if let (Some(stream), Some(c), Some(grid)) = (&mut series, &batch, &sim.series) {
                stream
                    .observe(&run, step, c, &mut |s| record(&mut output, grid, &mut last, s))
                    .map_err(invalid)?;
            }

            match (step, target) {
                (Progress::Batch(at), Some(stop)) if at > stop => return Err(interrupted(Fault::Missing, &run).into()),
                (Progress::Complete, Some(_)) => return Err(interrupted(Fault::Missing, &run).into()),
                (Progress::Batch(at), Some(stop)) if at == stop => {
                    complete = true;
                    break;
                }
                (Progress::Complete, None) => {
                    complete = true;
                    break;
                }
                _ => {}
            }

            if i.is_multiple_of(256) {
                progress.update(&mut out, Count::Simulation { tick: run.tick(), through, transitions: i })?;
            }
        }

        // The last permitted transition can itself finish the horizon.
        if !complete && (target.is_some() || !run.complete_through(through)) {
            return Err(interrupted(Fault::Exhausted, &run).into());
        }

        let periods = if let (Some(stream), Some(grid)) = (&mut series, &sim.series) {
            if target.is_none() {
                stream
                    .finish(&mut run, &mut |s| record(&mut output, grid, &mut last, s))
                    .map_err(invalid)?;
            }

            let coverage = stream.coverage();

            let partial_ticks = coverage
                .covered_until
                .saturating_sub(sim.plan.start + coverage.next * grid.specification().period);

            Some(crate::simulation::Periods {
                grid: grid.specification(),
                coverage,
                partial_ticks,
                last: &last,
            })
        } else {
            None
        };

        if save.is_none()
            && let Some(root) = &trade_archive
        {
            run.sync_trades().map_err(Problem::file(root))?;
        }

        let mut saved_hash = None;

        if let Some(path) = &save {
            progress.phase(&mut out, Phase::Saving, &path.to_string_lossy())?;

            let bytes = series
                .as_ref()
                .map_or_else(|| run.checkpoint(), |s| s.checkpoint(&run))
                .map_err(|f| error(f.into()))?;

            if output.is_some() {
                saved_hash = Some(crate::dataset::digest(&bytes));
            }

            publish(path, |file| file.write_all(&bytes)).map_err(Problem::file(path))?;
        }

        let scales = w.unit_scales(&sim.units);

        if let Some(mut o) = output {
            millrace::results::snapshot(&mut o.data, &run, &sim.units, &scales, &sim.account_paths)?;

            let plan = &sim.plan;

            let mut metadata = serde_json::json!({
                "module": module,
                "sources": crate::dataset::sources(w),
                "manifest_sha256": job_hash,
                "plan_sha256": format!("{:x}", sha2::digest::Output::<sha2::Sha256>::from(plan.digest)),
                "start": plan.start,
                "through": through,
                "ticks_per_second": plan.hz,
                "after_sequence": after_sequence,
                "end_sequence": run.sequence(),
                "end_tick": run.tick(),
                "last_batch": run.last_batch(),
                "pending": run.pending(),
                "trace_retained": plan.trace,
                "realisation": run.realisation(),
                "evidence": run.evidence(),
                "resumed_from_sha256": restored_hash,
                "checkpoint_sha256": saved_hash,
            });

            let series_counts = series.as_ref().map(|s| s.activations());

            if let (Some(series), Some(grid)) = (&periods, &sim.series) {
                metadata["series"] = serde_json::json!({
                    "specification": series.grid,
                    "coverage": series.coverage,
                    "partial_ticks": series.partial_ticks,
                    "kinds": grid.kinds(),
                    "scenario_revision": plan.revision,
                    "request_sites": sim.request_sites,
                    "contracts": sim.contracts,
                    "activations": series_counts,
                });
            }

            dataset.finish(
                o,
                "simulate",
                if target.is_some() {
                    "paused"
                } else {
                    "completed"
                },
                metadata,
            )?;
        }

        Report {
            series: periods,
            dataset: dataset.destination.as_deref(),
            module: &module,
            from_source,
            manifest: &manifest,
            through,
            paused: target.is_some(),
            restored,
            saved: save.as_deref(),
            units: &sim.units,
            scales: &scales,
            run: &run,
        }
        .write(&mut out, &presentation, renderer)?;

        Ok(())
    })
}

fn record(
    output: &mut Option<millrace_export::Publication>,
    plan: &millrace::series::Plan,
    last: &mut [Option<millrace::series::Sample>],
    s: millrace::series::Sample,
) -> std::io::Result<()> {
    if s.frequency.is_none() && s.actor.is_none() {
        last[s.request] = Some(s);
    }

    if let Some(o) = output {
        millrace::results::sample(&mut o.data, plan, s)?;
    }

    Ok(())
}
