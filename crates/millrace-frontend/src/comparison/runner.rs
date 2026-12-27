//! Both normal and explained comparisons advance exactly the same stream.
use super::{Aggregation, Commit, Failure, Fault, Progress, Realisation, Run, Simulation, Totals, explain, series};
use millrace_symbols::dynamics::Time;
use millrace_vm::dynamics::Machines;

pub(super) struct PathResult {
    pub totals: Totals,
    pub transitions: u64,
    pub peak_pending: usize,
}

pub(super) struct Runner<'a> {
    pub run: Run<'a>,
    pub batch: Commit,
    vm: Machines<'a>,
    stream: series::Stream<'a>,
    totals: Totals,
    remaining: u64,
    peak_pending: usize,
    // Drop open archive handles before cleaning up the directory on Windows.
    _archive: Option<tempfile::TempDir>,
}

impl<'a> Runner<'a> {
    pub fn new(sim: &'a Simulation, r: Realisation, modes: Vec<Aggregation>) -> Result<Self, Failure> {
        let grid = sim.series.as_ref().ok_or(Fault::Missing)?;
        let mut run = Run::replicate(&sim.plan, &[], r)?;

        let archive = if !sim.plan.market.venues.is_empty() {
            let dir = tempfile::tempdir().map_err(|_| Fault::TradeArchive)?;

            run.archive_trades(&dir.path().join("trades"))
                .map_err(|_| Fault::TradeArchive)?;

            Some(dir)
        } else {
            None
        };

        let stream = grid.stream(&run, false)?;

        Ok(Self {
            peak_pending: run.pending(),
            run,
            stream,
            vm: sim.prepare()?,
            remaining: sim.plan.work_limit,
            batch: Commit::new(grid.envelopes()),
            totals: Totals::new(modes),
            _archive: archive,
        })
    }

    fn advance(&mut self, end: u64) -> Result<Option<Time>, Failure> {
        while self.remaining > 0 {
            self.remaining -= 1;

            let step = self.run.step_into(end, &mut self.vm, &mut self.batch)?;

            self.peak_pending = self.peak_pending.max(self.run.pending());

            self.stream
                .observe(&self.run, step, &self.batch, &mut |s| self.totals.record(s))
                .map_err(|e| match e {
                    series::Error::Invalid(f) | series::Error::Sink(f) => f,
                })?;

            match step {
                Progress::Prefix(_) => continue,
                Progress::Complete => {
                    self.run.sync_trades().map_err(|_| Fault::TradeArchive)?;

                    return Ok(None);
                }
                Progress::Batch(at) => return Ok(Some(at)),
            }
        }

        Err(Fault::Exhausted.into())
    }

    fn result(self) -> PathResult {
        PathResult {
            totals: self.totals,
            transitions: self.run.sequence(),
            peak_pending: self.peak_pending,
        }
    }

    pub fn finish(mut self, end: u64) -> Result<PathResult, Failure> {
        while self.advance(end)?.is_some() {}

        Ok(self.result())
    }
}

/// Merge by economic time and batch. Never zip the Nth commit of one run
/// with the Nth of the other after an inserted or omitted action.
pub(super) fn explain(
    mut a: Runner,
    mut b: Runner,
    end: u64,
    log: &mut explain::Explanation,
) -> Result<(PathResult, PathResult), Failure> {
    let mut left = explain::Side::default();
    let mut right = explain::Side::default();
    let mut x = a.advance(end)?;
    let mut y = b.advance(end)?;

    while let Some(at) = x.into_iter().chain(y).min() {
        if !log.full() {
            left.capture((x == Some(at)).then_some(&a))?;
            right.capture((y == Some(at)).then_some(&b))?;
            log.compare(at, &left, &right);
        }

        if x == Some(at) {
            x = a.advance(end)?;
        }

        if y == Some(at) {
            y = b.advance(end)?;
        }
    }

    Ok((a.result(), b.result()))
}
