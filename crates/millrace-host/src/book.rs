use crate::{
    Reply, fail,
    model::{Revision, diagnostic},
    run::{Entry, Saved, Worker},
};
use millrace_protocol::host::{Command, PAGE, Target};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

pub(crate) fn position(id: u64, error: &str) -> Reply<usize> {
    id.checked_sub(1)
        .and_then(|offset| usize::try_from(offset).ok())
        .ok_or_else(|| fail(error))
}

pub enum Recovery {
    Execute,
    Covered(usize),
    Replay(usize),
    Image(Vec<u8>),
}

#[derive(Default)]
pub struct Book {
    pub growth: usize,
    pub(crate) budget: crate::budget::Budget,
    models: Vec<Revision>,
    workers: BTreeMap<u64, Worker>,
    runs: Vec<u64>,
    dormant: BTreeMap<u64, Vec<Entry>>,
    saved: Vec<(Target, Arc<Saved>)>,
}

impl Book {
    pub fn anchor(&self) -> &[u8] {
        self.saved.last().map_or(&[], |(_, s)| s.anchor())
    }

    pub fn list(&self) -> Value {
        let runs: Vec<_> = self
            .runs
            .iter()
            .enumerate()
            .filter(|(_, r)| **r != 0)
            .map(|(i, r)| Target { revision: *r, run: i as u64 + 1 })
            .collect();

        let saved: Vec<_> = self
            .saved
            .iter()
            .enumerate()
            .map(|(i, (target, _))| json!({"target":target,"id":i+1}))
            .collect();

        json!({"head": self.models.len(), "runs": runs, "checkpoints": saved})
    }

    pub fn model(&self, revision: u64) -> Reply<&Revision> {
        self.models.get(position(revision, "revision")?).ok_or_else(|| fail("revision"))
    }

    pub fn worker(&self, target: Target) -> Reply<&Worker> {
        if self.runs.get(position(target.run, "target")?) != Some(&target.revision) {
            return Err(fail("target"));
        }

        self.workers.get(&target.revision).ok_or_else(|| fail("run"))
    }

    fn next(&self, base: u64) -> Reply<u64> {
        if base != self.models.len() as u64 {
            return Err(fail("stale_revision"));
        }

        base.checked_add(1).ok_or_else(|| fail("capacity"))
    }

    fn install(&mut self, m: Revision) -> Reply {
        let result = json!({
            "revision": self.models.len()+1, "module": m.module, "diagnostics": m.diagnostics,
            "digest": m.simulation.as_ref().map(|s|s.plan.digest)
        });

        self.models.push(m);

        Ok(result)
    }

    fn start(&mut self, revision: u64, image: Option<Arc<Saved>>) -> Reply {
        let sim = self.model(revision)?.simulation.clone().ok_or_else(|| fail("manifest"))?;

        let run = self.runs.len() as u64 + 1;

        let status = if let std::collections::btree_map::Entry::Vacant(slot) = self.workers.entry(revision) {
            let worker = Worker::spawn(sim)?;
            let status = worker.ask(move |t| t.start(run, image))?;

            if let Some(history) = self.dormant.remove(&revision) {
                worker.ask(move |t| {
                    t.resume_history(history);

                    Ok(())
                })?;
            }

            slot.insert(worker);

            status
        } else {
            self.workers[&revision].ask(move |t| t.start(run, image))?
        };

        self.runs.push(revision);

        Ok(json!({"target":Target{revision,run},"status":status}))
    }

    pub(crate) fn active(&self, revision: u64) -> bool {
        self.workers.contains_key(&revision)
    }

    pub(crate) fn image_size(&self, id: u64) -> Reply<usize> {
        self.saved
            .get(position(id, "checkpoint")?)
            .map(|(_, s)| s.bytes())
            .ok_or_else(|| fail("checkpoint"))
    }

    pub(crate) fn execute(&mut self, c: Command, available: usize, recovery: Recovery) -> Reply {
        use Command::*;

        match c {
            Build { base, files, manifest } => {
                let id = self.next(base)?;

                self.install(Revision::build(id, files, manifest)?)
            }
            Refactor { base, files, manifest, moves } => {
                let id = self.next(base)?;
                let mut next = Revision::build(id, files, manifest)?;

                next.inherit(self.model(base)?, &moves)?;

                self.install(next)
            }
            Edit { base, element, text } => {
                let id = self.next(base)?;
                let m = self.model(base)?.edit(id, &element, &text)?;

                self.install(m)
            }
            Start { revision } => self.start(revision, None),
            Control { target, version, action } => {
                // Never let extra memory on restart turn a previously refused
                // batch into a commit. Interventions use transient validation
                // space only, so they still need the full scratch allowance.
                let available = match recovery {
                    Recovery::Covered(growth) | Recovery::Replay(growth) => {
                        if growth > available {
                            return Err(fail("memory"));
                        }

                        if matches!(action, millrace_protocol::host::Action::Intervene { .. }) {
                            available
                        } else {
                            growth
                        }
                    }
                    _ => available,
                };

                if let Recovery::Covered(growth) = recovery {
                    self.worker(target)?
                        .ask(move |t| t.cover(target.run, version, action, available))?;

                    self.budget.grow(target.run, growth);

                    return Ok(Value::Null);
                }

                let site = self.model(target.revision)?.site;

                let (mut value, issue, growth) = self
                    .worker(target)?
                    .ask(move |t| t.control(target.run, version, action, site, available))?;

                self.budget.grow(target.run, growth);
                self.growth = growth;

                if let Some(issue) = issue {
                    let m = self.model(target.revision)?;
                    let mut d = diagnostic(&m.workspace, &issue);

                    d["evidence"] = value.as_object_mut().unwrap().remove("failure").unwrap();
                    value["diagnostics"] = json!([d]);
                }

                Ok(value)
            }
            Release { target, version } => {
                let history = self.worker(target)?.ask(move |t| t.release(target.run, version))?;

                self.runs[position(target.run, "target")?] = 0;
                self.budget.release(target.run, history.is_some());

                if let Some(history) = history {
                    self.workers.remove(&target.revision);

                    if self.saved.iter().any(|(t, _)| t.revision == target.revision) {
                        self.dormant.insert(target.revision, history);
                    }
                }

                Ok(json!({"released":target}))
            }
            Checkpoint { target, version } => {
                let saved = self.worker(target)?.ask(move |t| match recovery {
                    Recovery::Image(image) if image.len() <= available => t.restore(target.run, version, image),
                    Recovery::Execute => t.get(target.run)?.save(target.run, version, available, available),
                    _ => Err(fail("checkpoint")),
                })?;

                let bytes = saved.bytes();
                let digest = saved.digest();

                self.budget.used += bytes;
                self.saved.push((target, Arc::new(saved)));

                Ok(json!({"checkpoint":self.saved.len(),"bytes":bytes,"digest":digest}))
            }
            Branch { target, checkpoint } => {
                let (origin, s) = self
                    .saved
                    .get(position(checkpoint, "checkpoint")?)
                    .ok_or_else(|| fail("checkpoint"))?;

                if *origin != target {
                    return Err(fail("target"));
                }

                self.start(target.revision, Some(s.clone()))
            }
            _ => Err(fail("command")),
        }
    }

    pub fn explain(&self, target: Target, index: usize, token: millrace_compilation::CancellationToken) -> Reply {
        let points = self
            .saved
            .iter()
            .filter(|(t, _)| t.revision == target.revision)
            .map(|(_, image)| image.clone())
            .collect();

        let mut value = self.worker(target)?.ask(move |t| t.explain(target.run, index, points, token))?;
        let m = self.model(target.revision)?;
        let route = &value["record"]["route"];

        let Some(manifest) = m.manifest.as_deref() else {
            return Err(fail("manifest"));
        };

        if let Some(b) = manifest
            .bindings
            .iter()
            .find(|b| &b["route"] == route || b["schedules"].as_array().is_some_and(|s| s.contains(route)))
        {
            m.explain_binding(&mut value, b)?;
        }

        Ok(value)
    }

    pub fn page(&self, target: Target, offset: usize, meta: Option<Value>, wire: &mut Option<Vec<u8>>) -> Reply {
        let buffer = wire.take();

        let (value, encoded) = self
            .worker(target)?
            .ask(move |t| t.get(target.run)?.encode_page(offset, meta, buffer))?;

        *wire = encoded;

        Ok(value)
    }

    pub fn compare(&self, left: Target, right: Target, token: &dyn millrace_base::Cancellation) -> Reply {
        let a = self.worker(left)?.ask(move |t| Ok(t.get(left.run)?.summary()))?;
        let b = self.worker(right)?.ask(move |t| Ok(t.get(right.run)?.summary()))?;
        let mut start = 0;

        let divergence = loop {
            if token.cancelled() {
                return Err(fail("cancelled"));
            }

            let page = |target: Target| self.worker(target)?.ask(move |t| Ok(t.get(target.run)?.evidence_page(start)));
            let x = page(left)?;
            let y = page(right)?;

            if let Some(i) = (0..x.len().max(y.len())).find(|&i| x.get(i) != y.get(i)) {
                let record = |target: Target| {
                    self.worker(target)?.ask(move |t| {
                        let live = t.get(target.run)?;

                        Ok(live.record_at(start + i))
                    })
                };

                break json!({"index":start+i,"left":record(left)?,"right":record(right)?});
            }

            if x.len() < PAGE {
                break Value::Null;
            }

            start += PAGE;
        };

        let mut comparison = json!({"same_summary":a==b});

        comparison["first"] = divergence;
        comparison["left"] = a;
        comparison["right"] = b;

        Ok(comparison)
    }
}
