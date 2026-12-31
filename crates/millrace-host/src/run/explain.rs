//! Demand-only replay. No observer hook, string or trace copy in a live kernel.
use super::{Live, Saved, Table};
use crate::{Reply, fail};
use millrace::dynamics::{Fault, Kernels, Outcome, Ports, Run, Value as Cell};
use millrace_base::Cancellation;
use serde_json::{Value, json};
use std::sync::Arc;

struct Probe<'a, K> {
    inner: &'a mut K,
    kernel: u32,
    skip: usize,
    capture: Option<Value>,
}

impl<K: Kernels> Kernels for Probe<'_, K> {
    fn configuration(&self) -> [u8; 32] {
        self.inner.configuration()
    }

    fn revision(&self) -> [u8; 32] {
        self.inner.revision()
    }

    fn evaluate(&mut self, entry: u32, inputs: Ports<'_>, results: &mut Vec<Option<Cell>>) -> Result<(), Fault> {
        if entry != self.kernel || self.capture.is_some() || self.skip != 0 {
            if entry == self.kernel && self.skip != 0 {
                self.skip -= 1;
            }

            return self.inner.evaluate(entry, inputs, results);
        }

        let values = std::cell::RefCell::new(vec![None; inputs.count]);

        let read = |i| {
            let v = (inputs.read)(i)?;

            values.borrow_mut()[i] = Some(v);

            Ok(v)
        };

        self.inner.evaluate(entry, Ports { read: &read, ..inputs }, results)?;

        self.capture = Some(json!({"inputs":values.into_inner(),"outputs":results}));

        Ok(())
    }

    fn validate_post(&mut self, entry: u32, inputs: Ports<'_>) -> Result<(), Fault> {
        self.inner.validate_post(entry, inputs)
    }
}

impl Table<'_> {
    pub fn explain(
        &mut self,
        id: u64,
        index: usize,
        points: Vec<Arc<Saved>>,
        token: millrace_compilation::CancellationToken,
    ) -> Reply {
        let state = self.runs.get(&id).ok_or_else(|| fail("run"))?;
        let trace = state.run.trace();
        let selected = trace.from_index(index).next().ok_or_else(|| fail("record"))?;
        let plan = &self.simulation.plan;

        if plan.route_ids.get(selected.route as usize).is_none() {
            return Ok(json!({"index":index,"record":state.record(selected)}));
        };

        let route = plan.route(selected.route);

        let mut answer =
            json!({"index":index,"record":state.record(selected),"route":route.name,"actions":route.actions});

        let Some(call) = &route.call else {
            return Ok(answer);
        };

        // A later checkpoint on a sibling branch is never a replay anchor.
        // Match the exact predecessor in this revision's shared lineage.
        let anchors: std::collections::BTreeMap<_, _> = points
            .iter()
            .filter(|s| s.records <= index)
            .filter_map(|s| {
                let i = s.last?;

                (self.history[i].run == s.origin).then_some((i, s))
            })
            .collect();

        let mut actions = Vec::new();
        let mut next = state.last;
        let mut anchor = None;

        while let Some(i) = next {
            if token.cancelled() {
                return Err(fail("cancelled"));
            }

            if let Some(point) = anchors.get(&i) {
                anchor = Some(point.as_ref());
                break;
            }

            let entry = &self.history[i];

            actions.push(entry);
            next = entry.previous;
        }

        let start = anchor.map_or(0, |s| s.records);

        answer["replayed_from"] = json!(start);

        // Each committed delivery to the selected route invokes its kernel once.
        let ordinal = |start: usize| -> Reply<Option<usize>> {
            let mut count = 0;

            for (i, r) in trace.from_index(start).take(index + 1 - start).enumerate() {
                if i % 256 == 0 && token.cancelled() {
                    return Err(fail("cancelled"));
                }

                if r.route == selected.route && r.outcome == Outcome::Delivery {
                    if r.delivery == selected.delivery {
                        return Ok(Some(count));
                    }

                    count += 1;
                }
            }

            Ok(None)
        };

        let Some(skip) = ordinal(start)? else {
            return Ok(answer);
        };

        let mut probe = Probe {
            inner: &mut self.machines,
            kernel: call.kernel,
            skip,
            capture: None,
        };

        let run = if let Some(s) = anchor {
            Run::restore(plan, &s.bytes)
        } else {
            Run::new(plan)
        }
        .map_err(|_| fail("replay"))?;

        let mut replay = Live {
            run,
            version: 0,
            remaining: anchor.map_or(0, |s| s.remaining),
            goal: anchor.and_then(|s| s.goal),
            intervention: anchor.and_then(|s| s.intervention.clone()),
            last: None,
        };

        for entry in actions.into_iter().rev() {
            let mut available = entry.budget;
            let failure = replay.apply(&entry.action, &mut probe, &|| token.cancelled(), &mut available, None)?;
            let observed = replay.run.trace();

            if observed.len() > index {
                if trace
                    .from_index(start)
                    .take(index + 1 - start)
                    .ne(observed.from_index(start).take(index + 1 - start))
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
                probe.skip = ordinal(observed.len())?.ok_or_else(|| fail("missing_evidence"))?;
                probe.capture = None;
            }
        }

        Err(fail("missing_evidence"))
    }
}
