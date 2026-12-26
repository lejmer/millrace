//! Demand-only replay. No observer hook, string or trace copy in a live kernel.
use super::{Live, Table};
use crate::{Reply, fail};
use millrace::dynamics::{Fault, Kernels, Outcome, Run, Value as Cell};
use serde_json::{Value, json};

struct Probe<'a, K> {
    inner: &'a mut K,
    kernel: u32,
    skip: usize,
    capture: Option<Value>,
}

impl<K: Kernels> Kernels for Probe<'_, K> {
    fn revision(&self) -> [u8; 32] {
        self.inner.revision()
    }

    fn evaluate(&mut self, entry: u32, inputs: &[Option<Cell>], results: &mut Vec<Cell>) -> Result<(), Fault> {
        self.inner.evaluate(entry, inputs, results)?;

        if entry == self.kernel && self.capture.is_none() {
            if self.skip == 0 {
                self.capture = Some(json!({"inputs":inputs,"outputs":results}));
            } else {
                self.skip -= 1;
            }
        }

        Ok(())
    }

    fn validate_post(&mut self, entry: u32, inputs: &[Option<Cell>]) -> Result<(), Fault> {
        self.inner.validate_post(entry, inputs)
    }
}

impl Table<'_> {
    pub fn explain(&mut self, id: u64, index: usize) -> Reply {
        let state = self.runs.get(&id).ok_or_else(|| fail("run"))?;
        let trace = state.run.trace();
        let selected = trace.from_index(index).next().ok_or_else(|| fail("record"))?;
        let plan = &self.simulation.plan;

        let Some(route) = plan.routes.get(selected.route as usize) else {
            return Ok(json!({"index":index,"record":state.record(selected)}));
        };

        let mut answer =
            json!({"index":index,"record":state.record(selected),"route":route.name,"actions":route.actions});

        let Some(call) = &route.call else {
            return Ok(answer);
        };

        if !trace
            .from_index(0)
            .take(index + 1)
            .any(|r| r.delivery == selected.delivery && r.route == selected.route && r.outcome == Outcome::Delivery)
        {
            return Ok(answer);
        }

        // A call is issued once, in delivery order, for each uncancelled
        // delivery to this route. Cancelled or failed trials leave no delivery.
        let count = |start: usize| {
            trace
                .from_index(start)
                .take(index + 1 - start)
                .filter(|r| r.route == selected.route && r.outcome == Outcome::Delivery)
                .take_while(|r| r.delivery != selected.delivery)
                .count()
        };

        let mut probe = Probe {
            inner: &mut self.machines,
            kernel: call.kernel,
            skip: count(0),
            capture: None,
        };

        let run = Run::new(plan).map_err(|_| fail("replay"))?;

        let mut replay = Live {
            run,
            version: 0,
            remaining: 0,
            goal: None,
            intervention: None,
            last: None,
        };

        let mut actions = Vec::new();
        let mut next = state.last;

        while let Some(i) = next {
            let entry = &self.history[i];

            actions.push(&entry.action);
            next = entry.previous;
        }

        for action in actions.into_iter().rev() {
            let failure = replay.apply(action, &mut probe)?;
            let observed = replay.run.trace();

            if observed.len() > index {
                if trace.iter().take(index + 1).ne(observed.iter().take(index + 1))
                    || state.record(selected) != replay.record(selected)
                {
                    return Err(fail("diverged"));
                }

                answer["activation"] = probe.capture.ok_or_else(|| fail("missing_evidence"))?;
                answer["ports"] = json!(call.inputs);
                answer["verified_through"] = json!(index);

                return Ok(answer);
            }

            if failure.is_some() {
                probe.skip = count(observed.len());
                probe.capture = None;
            }
        }

        Err(fail("missing_evidence"))
    }
}
