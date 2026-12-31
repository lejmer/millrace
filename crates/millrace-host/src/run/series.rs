//! Pull-only series pages. Replay the exact branch of accepted controls,
//! including its budgets, without a subscription or a mutable observer in Live.
use super::{Live, Table};
use crate::{Reply, fail};
use millrace::dynamics::{Commit, Progress, Run};
use millrace::series::{Audience, Sample, Stream};
use millrace_base::Cancellation;
use millrace_protocol::host::{PAGE, Target};
use serde_json::json;

pub(crate) struct Query {
    pub target: Target,
    pub reader: Audience,
    pub name: String,
    pub first: u64,
    pub periods: u64,
    pub offset: usize,
    pub evidence_offset: usize,
    pub version: Option<u64>,
}

#[derive(Default)]
struct Rows {
    skip: usize,
    rows: Vec<Sample>,
    more: bool,
}

impl Rows {
    fn push(&mut self, s: Sample) -> Result<(), std::convert::Infallible> {
        if self.skip > 0 {
            self.skip -= 1;
        } else if self.rows.len() < PAGE {
            self.rows.push(s);
        } else {
            self.more = true;
        }

        Ok(())
    }
}

pub(super) struct Page<'a> {
    pub batch: Commit,
    pub(super) stream: Stream<'a>,
    rows: Rows,
}

impl Page<'_> {
    pub(super) fn observe(&mut self, run: &Run<'_>, progress: Progress) -> Reply<()> {
        self.stream
            .observe(run, progress, &self.batch, &mut |s| self.rows.push(s))
            .map_err(|_| fail("series"))
    }
}

impl Table<'_> {
    pub(crate) fn series(&mut self, q: Query, token: millrace_compilation::CancellationToken) -> Reply {
        let live = self.runs.get(&q.target.run).ok_or_else(|| fail("run"))?;
        let grid = self.simulation.series.as_ref().ok_or_else(|| fail("denied"))?;
        let id = grid.select(&q.name, q.reader).map_err(|_| fail("denied"))?;

        if q.periods == 0 {
            return Err(fail("range"));
        }

        if matches!(q.reader, Audience::Actor(_)) {
            // Completed scalar periods form an immutable prefix. An actor can
            // page that prefix without learning the private control version.
            if q.evidence_offset != 0 || q.version.is_some() {
                return Err(fail("denied"));
            }
        } else if (q.offset > 0 || q.evidence_offset > 0) && q.version.is_none() {
            return Err(fail("range"));
        }

        if let Some(v) = q.version {
            live.check(v)?;
        }

        let plan = &self.simulation.plan;
        let run = Run::new(plan).map_err(|_| fail("replay"))?;

        let stream = grid
            .stream(&run, false)
            .and_then(|s| s.window(id, q.first, q.periods))
            .map_err(|_| fail("range"))?;

        let mut page = Page {
            batch: Commit::new(grid.envelopes()),
            stream,
            rows: Rows { skip: q.offset, ..Default::default() },
        };

        let mut replay = Live {
            run,
            version: 0,
            remaining: 0,
            goal: None,
            intervention: None,
            last: None,
        };

        let mut entries = Vec::new();
        let mut at = live.last;

        while let Some(i) = at {
            if token.cancelled() {
                return Err(fail("cancelled"));
            }

            let entry = &self.history[i];

            entries.push(entry);
            at = entry.previous;
        }

        for entry in entries.into_iter().rev() {
            let mut available = entry.budget;

            replay.apply(
                &entry.action,
                &mut self.machines,
                &|| token.cancelled(),
                &mut available,
                Some(&mut page),
            )?;
        }

        if replay.run.sequence() != live.run.sequence()
            || replay.run.tick() != live.run.tick()
            || replay.run.last_batch() != live.run.last_batch()
            || replay.run.balances() != live.run.balances()
            || replay.run.state() != live.run.state()
            || replay.run.evidence() != live.run.evidence()
            || replay.run.trace() != live.run.trace()
        {
            return Err(fail("diverged"));
        }

        page.stream
            .finish(&mut replay.run, &mut |s| page.rows.push(s))
            .map_err(|_| fail("series"))?;

        if page.rows.skip != 0 {
            return Err(fail("range"));
        }

        let mut result = json!({
            "target": q.target,
            "name": q.name,
            "kind": grid.kinds()[id],
            "first": q.first,
            "period_ticks": grid.specification().period,
            "coverage": page.stream.coverage(),
            "ticks_per_second": plan.hz,
            "scenario_revision": plan.revision,
            "rows": page.rows.rows,
            "next": page.rows.more.then(|| q.offset + PAGE),
        });

        if !matches!(q.reader, Audience::Actor(_)) {
            result["version"] = json!(live.version);

            // Page individual clauses. A single kernel may itself have many guards.
            let counts = page.stream.activations();

            let mut clauses = self
                .simulation
                .contracts
                .iter()
                .flat_map(|(kernel, scope)| scope.clauses.iter().map(move |site| (kernel, scope, site)));

            for _ in 0..q.evidence_offset {
                clauses.next().ok_or_else(|| fail("range"))?;
            }

            let contracts: Vec<_> = clauses
                .by_ref()
                .take(PAGE)
                .map(|(kernel, scope, site)| {
                    json!({
                        "kernel": kernel,
                        "binding": scope.binding,
                        "definition": scope.definition,
                        "handler": scope.handler,
                        "clause": site,
                        "activations": counts.get(kernel).copied().unwrap_or(0),
                    })
                })
                .collect();

            result["evidence"] = json!({
                "arm": grid.specification().arm,
                "definition": grid.specification().requests[id],
                "plan": plan.digest,
                "realisation": live.run.realisation(),
                "request_site": self.simulation.request_sites.get(id),
                "contracts": contracts,
                "next": clauses.next().map(|_| q.evidence_offset + PAGE),
            });
        } else {
            // Actor-visible sources are scalar. Never reveal the size or order of the private request set.
            if let Some(rows) = result["rows"].as_array_mut() {
                for row in rows {
                    row.as_object_mut().unwrap().remove("request");
                }
            }
        }

        Ok(result)
    }
}
