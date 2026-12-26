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
        save,
        presentation,
    } = cmd
    else {
        unreachable!()
    };

    let mut progress = Monitor::new(&presentation, renderer.locale, renderer.color, renderer.format);
    let name = manifest.to_string_lossy();

    progress.start(out, "simulate", &name)?;

    progress.run(out, |progress, mut out| {
        progress.phase(&mut out, Phase::Compiling, &input.file.to_string_lossy())?;
        load(w, paths(input))?;

        let site = w.parse(0, &|| false).unwrap().unwrap().tree.roots().next().unwrap().span();
        let module = entry(w);

        progress.phase(&mut out, Phase::Binding, &module)?;

        let job: Job = {
            let bytes = std::fs::read(&manifest).map_err(Problem::file(&manifest))?;

            serde_json::from_slice(&bytes).map_err(|e| Problem::file(&manifest)(e.into()))?
        };

        progress.phase(&mut out, Phase::Preparing, &name)?;

        let sim = w.simulation(&module, job, site)?;
        let error = |f| diagnostic(site, f, true);
        let mut machines = sim.prepare().map_err(|f| error(f.into()))?;

        let mut run = if let Some(path) = &resume {
            progress.phase(&mut out, Phase::Restoring, &path.to_string_lossy())?;

            Run::restore(&sim.plan, &std::fs::read(path).map_err(Problem::file(path))?)
        } else {
            Run::new(&sim.plan)
        }
        .map_err(error)?;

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
            let step = run
                .step(through, &mut machines)
                .map_err(|f| diagnostic(machines.site.unwrap_or(site), f, true))?;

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

        if let Some(path) = &save {
            progress.phase(&mut out, Phase::Saving, &path.to_string_lossy())?;

            let bytes = run.checkpoint().map_err(|f| error(f.into()))?;

            publish(path, |file| file.write_all(&bytes)).map_err(Problem::file(path))?;
        }

        let scales = w.unit_scales(&sim.units);

        Report {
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
