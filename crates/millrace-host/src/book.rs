use crate::{
    Reply, fail,
    model::{Revision, diagnostic},
    run::{Saved, Worker},
};
use millrace_protocol::host::{Command, PAGE, Target};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Default)]
pub struct Book {
    models: Vec<Revision>,
    workers: BTreeMap<u32, Worker>,
    runs: Vec<u32>,
    saved: Vec<(Target, Arc<Saved>)>,
    saved_bytes: usize,
}

impl Book {
    pub fn list(&self) -> Value {
        let runs: Vec<_> = self
            .runs
            .iter()
            .enumerate()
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

    pub fn model(&self, revision: u32) -> Reply<&Revision> {
        self.models
            .get(revision.wrapping_sub(1) as usize)
            .ok_or_else(|| fail("revision"))
    }

    pub fn worker(&self, target: Target) -> Reply<&Worker> {
        if self.runs.get(target.run.wrapping_sub(1) as usize) != Some(&target.revision) {
            return Err(fail("target"));
        }

        self.workers.get(&target.revision).ok_or_else(|| fail("run"))
    }

    fn next(&self, base: u32) -> Reply<u32> {
        if base as usize != self.models.len() {
            return Err(fail("stale_revision"));
        }

        if base >= 256 {
            return Err(fail("capacity"));
        }

        Ok(base + 1)
    }

    fn install(&mut self, m: Revision) -> Reply {
        let result = json!({
            "revision": self.models.len()+1, "module": m.module, "diagnostics": m.diagnostics,
            "digest": m.simulation.as_ref().map(|s|s.plan.digest)
        });

        self.models.push(m);

        Ok(result)
    }

    fn start(&mut self, revision: u32, image: Option<Arc<Saved>>) -> Reply {
        let sim = self.model(revision)?.simulation.clone().ok_or_else(|| fail("manifest"))?;

        if self.runs.len() >= 128 || self.workers.len() >= 16 && !self.workers.contains_key(&revision) {
            return Err(fail("capacity"));
        }

        if let std::collections::btree_map::Entry::Vacant(slot) = self.workers.entry(revision) {
            slot.insert(Worker::spawn(sim)?);
        }

        let run = self.runs.len() as u64 + 1;
        let status = self.workers[&revision].ask(move |t| t.start(run, image))?;

        self.runs.push(revision);

        Ok(json!({"target":Target{revision,run},"status":status}))
    }

    pub fn apply(&mut self, c: Command) -> Reply {
        use Command::*;

        match c {
            Build { base, files, manifest } => {
                let id = self.next(base)?;

                self.install(Revision::build(id, files, manifest)?)
            }
            Edit { base, element, text } => {
                let id = self.next(base)?;
                let m = self.model(base)?.edit(id, &element, &text)?;

                self.install(m)
            }
            Start { revision } => self.start(revision, None),
            Control { target, version, action } => {
                let site = self.model(target.revision)?.site;

                let (mut value, issue) = self
                    .worker(target)?
                    .ask(move |t| t.control(target.run, version, action, site))?;

                if let Some(issue) = issue {
                    let m = self.model(target.revision)?;
                    let mut d = diagnostic(&m.workspace, &issue);

                    d["evidence"] = value.as_object_mut().unwrap().remove("failure").unwrap();
                    value["diagnostics"] = json!([d]);
                }

                Ok(value)
            }
            Checkpoint { target, version } => {
                let saved = self.worker(target)?.ask(move |t| t.get(target.run)?.save(version))?;

                if self.saved.len() >= 256 || saved.bytes() > (256 << 20) - self.saved_bytes {
                    return Err(fail("capacity"));
                }

                let bytes = saved.bytes();
                let digest = saved.digest();

                self.saved_bytes += bytes;
                self.saved.push((target, Arc::new(saved)));

                Ok(json!({"checkpoint":self.saved.len(),"bytes":bytes,"digest":digest}))
            }
            Branch { target, checkpoint } => {
                let (origin, s) = self
                    .saved
                    .get(checkpoint.wrapping_sub(1) as usize)
                    .ok_or_else(|| fail("checkpoint"))?;

                if *origin != target {
                    return Err(fail("target"));
                }

                self.start(target.revision, Some(s.clone()))
            }
            _ => Err(fail("command")),
        }
    }

    pub fn explain(&self, target: Target, index: usize) -> Reply {
        let mut value = self.worker(target)?.ask(move |t| t.explain(target.run, index))?;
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

    pub fn page(&self, target: Target, offset: usize) -> Reply<Vec<Value>> {
        self.worker(target)?.ask(move |t| t.get(target.run)?.page(offset))
    }

    pub fn compare(&self, left: Target, right: Target) -> Reply {
        let a = self.worker(left)?.ask(move |t| Ok(t.get(left.run)?.summary()))?;
        let b = self.worker(right)?.ask(move |t| Ok(t.get(right.run)?.summary()))?;
        let mut start = 0;

        let divergence = loop {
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
