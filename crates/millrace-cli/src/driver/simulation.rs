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
    let manifest = manifest.unwrap_or_else(|| input.file.with_extension("json"));
    let name = manifest.to_string_lossy();

    progress.start(out, "simulate", &name)?;

    progress.run(out, |progress, mut out| {
        progress.phase(&mut out, Phase::Compiling, &input.file.to_string_lossy())?;
        load(w, paths(input))?;

        let site = w.parse(0, &|| false).unwrap().unwrap().tree.roots().next().unwrap().span();
        let module = entry(w);

        progress.phase(&mut out, Phase::Binding, &module)?;

        let job_hash;

        let job: Job = {
            let bytes = std::fs::read(&manifest).map_err(Problem::file(&manifest))?;

            job_hash = dataset.destination.as_ref().map(|_| crate::dataset::digest(&bytes));

            serde_json::from_slice(&bytes).map_err(|e| Problem::file(&manifest)(e.into()))?
        };

        progress.phase(&mut out, Phase::Preparing, &name)?;

        let sim = w.simulation(&module, job, site)?;
        let error = |f| diagnostic(site, f, true);

        if trade_archive.is_some() && sim.plan.trace {
            return Err(error(Fault::ArchiveRetention.into()).into());
        }

        let mut machines = sim.prepare().map_err(|f| error(f.into()))?;

        let mut output = if dataset.destination.is_some() {
            dataset.open(millrace::results::schemas(), millrace::results::defaults(&sim.plan))?
        } else {
            None
        };

        let mut batch = output.as_ref().map(|o| millrace::results::capture(&o.data));
        let mut restored_hash = None;

        let mut run = if let Some(path) = &resume {
            progress.phase(&mut out, Phase::Restoring, &path.to_string_lossy())?;

            let bytes = std::fs::read(path).map_err(Problem::file(path))?;

            if output.is_some() {
                restored_hash = Some(crate::dataset::digest(&bytes));
            }

            match &trade_archive {
                Some(root) => Run::restore_archived(&sim.plan, &bytes, root),
                None => Run::restore(&sim.plan, &bytes),
            }
        } else if let Some(c) = &mut batch {
            Run::new_with_commit(&sim.plan, c)
        } else {
            Run::new(&sim.plan)
        }
        .map_err(error)?;

        if resume.is_none()
            && let Some(root) = &trade_archive
        {
            run.archive_trades(root).map_err(Problem::file(root))?;

            // A failed first invocation must itself have a recoverable cut.
            let origin = root.join("start.mrc");
            let bytes = run.checkpoint().map_err(|f| error(f.into()))?;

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

        if save.is_none()
            && let Some(root) = &trade_archive
        {
            run.sync_trades().map_err(Problem::file(root))?;
        }

        let mut saved_hash = None;

        if let Some(path) = &save {
            progress.phase(&mut out, Phase::Saving, &path.to_string_lossy())?;

            let bytes = run.checkpoint().map_err(|f| error(f.into()))?;

            if output.is_some() {
                saved_hash = Some(crate::dataset::digest(&bytes));
            }

            publish(path, |file| file.write_all(&bytes)).map_err(Problem::file(path))?;
        }

        let scales = w.unit_scales(&sim.units);

        if let Some(mut o) = output {
            millrace::results::snapshot(&mut o.data, &run, &sim.units, &scales, &sim.account_paths)?;

            let plan = &sim.plan;

            let metadata = serde_json::json!({
                "module":module,"sources":crate::dataset::sources(w),"manifest_sha256":job_hash,
                "plan_sha256":format!("{:x}",sha2::digest::Output::<sha2::Sha256>::from(plan.digest)),
                "start":plan.start,"through":through,"ticks_per_second":plan.hz,
                "after_sequence":after_sequence,"end_sequence":run.sequence(),"end_tick":run.tick(),
                "last_batch":run.last_batch(),"pending":run.pending(),"trace_retained":plan.trace,
                "realisation":run.realisation(),"evidence":run.evidence(),
                "resumed_from_sha256":restored_hash,"checkpoint_sha256":saved_hash,
            });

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
            dataset: dataset.destination.as_deref(),
            module: &module,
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
