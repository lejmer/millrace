use super::{Command, Problem, Result, Workspace, entry, load, paths, publish};
use millrace::dynamics::{Evidence, Realisation, Record, Value};
use std::io::{self, Write};

#[derive(serde::Serialize)]
struct Report<'a> {
    manifest: [u8; 32],
    tick: u64,
    pending: usize,
    balances: &'a [i64],
    state: &'a [Value],
    market: &'a millrace::market::State,
    resources: &'a millrace::market::Resources,
    posted: &'a [bool],
    realisation: Realisation,
    evidence: Evidence,
    processes: Vec<Option<f64>>,
    trace: &'a [Record],
}

pub(super) fn execute(w: &mut Workspace, cmd: Command, out: &mut impl Write) -> Result<()> {
    let Command::Simulate {
        input,
        manifest,
        through,
        pause_after,
        resume,
        save,
    } = cmd
    else {
        unreachable!()
    };

    use millrace::dynamics::{Fault, Progress, Run, Time};
    use millrace_frontend::dynamics::{Job, diagnostic};
    load(w, paths(input))?;

    let site = w.parse(0, &|| false).unwrap().unwrap().tree.roots().next().unwrap().span();
    let bytes = std::fs::read(&manifest).map_err(Problem::file(&manifest))?;
    let job: Job = serde_json::from_slice(&bytes).map_err(|e| Problem::file(&manifest)(e.into()))?;
    let sim = w.simulation(&entry(w), job, site)?;
    let error = |f| diagnostic(site, f, true);
    let mut machines = sim.prepare().map_err(|f| error(f.into()))?;

    let mut run = if let Some(path) = resume {
        Run::restore(&sim.plan, &std::fs::read(&path).map_err(Problem::file(&path))?)
    } else {
        Run::new(&sim.plan)
    }
    .map_err(error)?;

    if let [tick, batch] = pause_after.as_slice() {
        let target = Time::new(*tick, u32::try_from(*batch).map_err(|_| error(Fault::InvalidTime.into()))?);
        let mut reached = false;

        for _ in 0..sim.plan.work_limit {
            match run
                .step(through, &mut machines)
                .map_err(|f| diagnostic(machines.site.unwrap_or(site), f, true))?
            {
                Progress::Batch(at) if at == target => {
                    reached = true;
                    break;
                }
                Progress::Batch(at) if at > target => return Err(error(Fault::Missing.into()).into()),
                Progress::Complete => return Err(error(Fault::Missing.into()).into()),
                _ => {}
            }
        }

        if !reached {
            return Err(error(Fault::Exhausted.into()).into());
        }
    } else {
        run.advance(through, &mut machines)
            .map_err(|f| diagnostic(machines.site.unwrap_or(site), f, true))?;
    }

    if let Some(path) = save {
        let bytes = run.checkpoint().map_err(|f| error(f.into()))?;

        publish(&path, |file| file.write_all(&bytes)).map_err(Problem::file(&path))?;
    }

    let report = Report {
        manifest: sim.plan.digest,
        tick: run.tick(),
        pending: run.pending(),
        balances: run.balances(),
        state: run.state(),
        market: run.market(),
        resources: run.resources(),
        posted: run.posted(),
        realisation: run.realisation(),
        evidence: run.evidence(),
        processes: (0..sim.plan.processes.len()).map(|i| run.process(i as u32)).collect(),
        trace: run.trace(),
    };

    serde_json::to_writer(&mut *out, &report).map_err(io::Error::from)?;
    writeln!(out)?;

    Ok(())
}
