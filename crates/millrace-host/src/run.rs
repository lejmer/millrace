//! The executor owns the plan on its stack. All commands rendezvous at
//! commit boundaries. Runs share immutable code and one set of VM scratch.
mod directory;
mod encode;
mod explain;
mod series;
mod view;

pub(super) use series::Query;

use crate::{Reply, fail};
use millrace::{
    dynamics::{Failure, Fault, Kernels, Progress, Run},
    network::Change,
};
use millrace_frontend::dynamics::Simulation;
use millrace_protocol::host::{Action, Step};
use millrace_vm::dynamics::Machines;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{
    Arc,
    mpsc::{SyncSender, sync_channel},
};

struct Intervention {
    after: u64,
    changes: Vec<Change>,
}

pub struct Live<'p> {
    run: Run<'p>,
    pub version: u64,
    goal: Option<u64>,
    remaining: u64,
    intervention: Option<Arc<Intervention>>,
    last: Option<usize>,
}

pub struct Saved {
    pub origin: u64,
    goal: Option<u64>,
    remaining: u64,
    records: usize,
    bytes: Vec<u8>,
    intervention: Option<Arc<Intervention>>,
    last: Option<usize>,
}

impl Saved {
    pub fn anchor(&self) -> &[u8] {
        if self.goal.is_none() && self.intervention.is_none() {
            &self.bytes
        } else {
            &[]
        }
    }

    pub fn digest(&self) -> [u8; 32] {
        use sha2::{Digest, Sha256};

        Sha256::digest(&self.bytes).into()
    }

    pub fn bytes(&self) -> usize {
        self.bytes.len()
    }
}

// One entry per accepted control. Branches and saved images retain a
// single index regardless of how much history precedes the fork.
pub(crate) struct Entry {
    run: u64,
    budget: usize,
    previous: Option<usize>,
    action: Action,
}

pub struct Table<'p> {
    directory: std::sync::OnceLock<directory::Directory>,
    history: Vec<Entry>,
    simulation: &'p Simulation,
    machines: Machines<'p>,
    runs: BTreeMap<u64, Live<'p>>,
}

type Task = Box<dyn FnOnce(&mut Table<'_>) + Send>;

pub struct Worker(SyncSender<Task>);

impl Worker {
    pub fn spawn(sim: Arc<Simulation>) -> Reply<Self> {
        let (tx, rx) = sync_channel::<Task>(0);

        let (ready, start) = sync_channel(0);

        std::thread::Builder::new()
            .name("millrace-revision".into())
            .spawn(move || {
                let Ok(machines) = sim.prepare() else {
                    return;
                };

                let mut state = Table {
                    directory: Default::default(),
                    history: Vec::new(),
                    simulation: &sim,
                    machines,
                    runs: BTreeMap::new(),
                };

                if ready.send(()).is_ok() {
                    for task in rx {
                        task(&mut state);
                    }
                }
            })
            .map_err(|_| fail("capacity"))?;

        start.recv().map_err(|_| fail("prepare"))?;

        Ok(Self(tx))
    }

    pub fn ask<T: Send + 'static>(&self, f: impl FnOnce(&mut Table<'_>) -> Reply<T> + Send + 'static) -> Reply<T> {
        let (tx, rx) = sync_channel(0);

        self.0
            .send(Box::new(move |t| {
                let _ = tx.send(f(t));
            }))
            .map_err(|_| fail("executor"))?;

        rx.recv().map_err(|_| fail("executor"))?
    }
}

impl Table<'_> {
    pub fn start(&mut self, id: u64, saved: Option<Arc<Saved>>) -> Reply {
        let plan = &self.simulation.plan;

        let run = if let Some(s) = &saved {
            Run::restore(plan, &s.bytes)
        } else {
            Run::new(plan)
        }
        .map_err(|_| fail("checkpoint"))?;

        let state = Live {
            run,
            version: 0,
            remaining: 0,
            goal: None,
            intervention: saved.as_ref().and_then(|s| s.intervention.clone()),
            last: saved.as_ref().and_then(|s| s.last),
        };

        let status = state.status();

        self.runs.insert(id, state);

        Ok(status)
    }

    pub fn cover(&mut self, id: u64, version: u64, action: Action, budget: usize) -> Reply<()> {
        let state = self.runs.get_mut(&id).ok_or_else(|| fail("run"))?;

        state.check(version)?;
        state.version += 1;

        let previous = state.last.replace(self.history.len());

        self.history.push(Entry { run: id, previous, action, budget });

        Ok(())
    }

    pub fn restore(&mut self, id: u64, version: u64, bytes: Vec<u8>) -> Reply<Saved> {
        let state = self.runs.get_mut(&id).ok_or_else(|| fail("run"))?;

        state.check(version)?;
        state.run = Run::restore(&self.simulation.plan, &bytes).map_err(|_| fail("checkpoint"))?;
        state.goal = None;
        state.intervention = None;
        state.remaining = 0;

        Ok(Saved {
            origin: id,
            records: state.run.trace().len(),
            last: state.last,
            bytes,
            goal: None,
            remaining: 0,
            intervention: None,
        })
    }

    pub fn release(&mut self, id: u64, version: u64) -> Reply<Option<Vec<Entry>>> {
        self.get(id)?.check(version)?;
        self.runs.remove(&id);

        Ok(self.runs.is_empty().then(|| std::mem::take(&mut self.history)))
    }

    pub fn resume_history(&mut self, history: Vec<Entry>) {
        self.history = history;
    }

    pub fn get(&self, id: u64) -> Reply<&Live<'_>> {
        self.runs.get(&id).ok_or_else(|| fail("run"))
    }

    pub fn control(
        &mut self,
        id: u64,
        expected: u64,
        action: Action,
        site: millrace_source::SourceSpan,
        budget: usize,
    ) -> Reply<(Value, Option<millrace_diagnostics::Issue>, usize)> {
        let state = self.runs.get_mut(&id).ok_or_else(|| fail("run"))?;

        state.check(expected)?;
        self.machines.site = None;

        let mut available = budget;
        let error = state.apply(&action, &mut self.machines, &|| false, &mut available, None)?;

        let previous = state.last.replace(self.history.len());

        self.history.push(Entry { run: id, previous, action, budget });

        let issue = error
            .map(|failure| millrace_frontend::dynamics::diagnostic(self.machines.site.unwrap_or(site), failure, true));

        let mut status = state.status();

        if let Some(f) = error {
            status["failure"] = json!({
                "fault": format!("{:?}", f.fault), "at": f.time, "sequence": f.sequence,
                "delivery": f.delivery, "route": f.route
            });
        }

        Ok((status, issue, budget - available))
    }
}

impl Live<'_> {
    fn check(&self, expected: u64) -> Reply<()> {
        if self.version != expected {
            return Err(fail("stale_command"));
        }

        Ok(())
    }

    pub fn save(&self, id: u64, expected: u64, limit: usize, available: usize) -> Reply<Saved> {
        self.check(expected)?;

        let bytes = self.run.checkpoint_with_budget(limit, available).map_err(|f| match f {
            Fault::Exhausted => fail("capacity"),
            _ => fail("checkpoint"),
        })?;

        Ok(Saved {
            origin: id,
            goal: self.goal,
            remaining: self.remaining,
            records: self.run.trace().len(),
            bytes,
            intervention: self.intervention.clone(),
            last: self.last,
        })
    }

    fn status(&self) -> Value {
        json!({
            "version": self.version, "sequence": self.run.sequence(), "tick": self.run.tick(),
            "running": self.goal, "pending": self.run.pending(), "records": self.run.trace().len(),
            "intervention": self.intervention.as_ref().map(|p|p.after)
        })
    }

    fn apply(
        &mut self,
        action: &Action,
        kernels: &mut impl Kernels,
        cancelled: &dyn Fn() -> bool,
        available: &mut usize,
        mut page: Option<&mut series::Page<'_>>,
    ) -> Reply<Option<Failure>> {
        let (horizon, quantum, unit) = match action {
            Action::Pause => {
                self.goal = None;
                self.version += 1;

                return Ok(None);
            }
            Action::Intervene { after, changes } => {
                if *after <= self.run.tick()
                    || *after > i64::MAX as u64
                    || changes.is_empty()
                    || self.intervention.is_some()
                {
                    return Err(fail("effective_time"));
                }

                // Validate the entire edit against a private topology before accepting it.
                let bytes = self
                    .run
                    .checkpoint_with_budget(*available / 2, *available / 2)
                    .map_err(|f| match f {
                        Fault::Exhausted => fail("capacity"),
                        _ => fail("checkpoint"),
                    })?;

                let mut trial = Run::restore(self.run.plan(), &bytes).map_err(|_| fail("checkpoint"))?;

                trial.edit(trial.sequence(), changes).map_err(|_| fail("intervention"))?;
                self.intervention = Some(Arc::new(Intervention { after: *after, changes: changes.clone() }));
                self.version += 1;

                return Ok(None);
            }
            Action::Resume { through, quantum } => (*through, u64::from(*quantum), None),
            Action::Continue { quantum } => (self.goal.ok_or_else(|| fail("paused"))?, u64::from(*quantum), None),
            Action::Step { through, unit } => (*through, self.run.plan().work_limit, Some(*unit)),
        };

        if horizon < self.run.tick() || horizon > i64::MAX as u64 || quantum == 0 {
            return Err(fail("range"));
        }

        self.version += 1;
        self.goal = None;

        let mut stop = horizon;

        if !matches!(action, Action::Continue { .. }) {
            self.remaining = self.run.plan().work_limit;
        }

        for _ in 0..quantum.min(self.remaining) {
            if cancelled() {
                return Err(fail("cancelled"));
            }

            self.remaining -= 1;

            let boundary = self.intervention.as_ref().map_or(stop, |p| stop.min(p.after));

            let progress = match self.run.step_with_capture(
                boundary,
                kernels,
                |_, growth| {
                    *available = available.checked_sub(growth).ok_or(Fault::Exhausted)?;

                    Ok(())
                },
                page.as_deref_mut().map(|p| &mut p.batch),
            ) {
                Ok(p) => p,
                Err(f) => return Ok(Some(f)),
            };

            if let Some(p) = page.as_deref_mut() {
                p.observe(&self.run, progress)?;
            }

            if self.intervention.as_ref().is_some_and(|p| p.after == boundary) && self.run.complete_through(boundary) {
                let edit = self.intervention.as_ref().unwrap();

                if let Err(f) = self.run.edit(self.run.sequence(), &edit.changes) {
                    return Ok(Some(f.into()));
                }

                if let Some(p) = page.as_deref_mut() {
                    p.stream.observe_edit(&self.run).map_err(|_| fail("series"))?;
                }

                self.intervention = None;
            }

            match (progress, unit) {
                (Progress::Batch(_), Some(Step::Batch)) => return Ok(None),
                (Progress::Batch(at), Some(Step::Time)) => stop = at.tick,
                _ => {}
            }

            if self.run.complete_through(stop) {
                return Ok(None);
            }
        }

        if self.remaining == 0 || unit.is_some() {
            return Ok(Some(Failure {
                time: millrace::dynamics::Time::new(self.run.tick(), 0),
                sequence: self.run.sequence(),
                ..Fault::Exhausted.into()
            }));
        }

        self.goal = Some(horizon);

        Ok(None)
    }
}
