//! A reusable CPU pool shared by experiments, independent systems and
//! disjoint row partitions. Workers never publish results.
use crate::{ActivationError, CommittedBatch, Simulation};
use millrace_backend::{BatchInputs, BatchOutputs, Destination, EvalError, KernelWorker, OutputColumn, Selection};
use rayon::prelude::*;

use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Forward,
    Reverse,
}

pub struct Compute {
    pool: rayon::ThreadPool,
    scratch_limit: usize,
    reserved: AtomicUsize,
}

impl Compute {
    pub fn new(workers: NonZeroUsize) -> Result<Self, rayon::ThreadPoolBuildError> {
        Self::with_scratch_limit(workers, usize::MAX)
    }

    /// Cap the combined additional kernel payload and partition views of
    /// live teams. A simulation's base storage is accounted separately.
    pub fn with_scratch_limit(workers: NonZeroUsize, bytes: usize) -> Result<Self, rayon::ThreadPoolBuildError> {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(workers.get()).build()?;

        Ok(Self {
            pool,
            scratch_limit: bytes,
            reserved: AtomicUsize::new(0),
        })
    }

    pub fn reserved_bytes(&self) -> usize {
        self.reserved.load(Ordering::Relaxed)
    }

    pub(super) fn reserve(&self, desired: usize, per_slot: usize, limit: usize) -> Reservation<'_> {
        // Only the counter is shared. Rayon and exclusive run borrows
        // synchronise the payload itself. Never block a nested pool job.
        let mut used = self.reserved_bytes();

        loop {
            let available = (self.scratch_limit - used).min(limit);
            let slots = desired.min(available / per_slot);

            if slots < 2 || self.workers() == 1 {
                return Reservation { pool: self, slots: 0, bytes: 0 };
            }

            let bytes = slots * per_slot;

            match self
                .reserved
                .compare_exchange_weak(used, used + bytes, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return Reservation { pool: self, slots, bytes },
                Err(actual) => used = actual,
            }
        }
    }

    pub fn workers(&self) -> usize {
        self.pool.current_num_threads()
    }

    /// The caller provides one disjoint staging slot per independent job.
    /// Merge proposals in economic order only after all jobs have returned.
    pub fn evaluate<T: Send>(&self, jobs: &mut [T], f: impl Fn(usize, &mut T) + Sync + Send) {
        self.pool
            .install(|| jobs.par_iter_mut().enumerate().for_each(|(i, job)| f(i, job)));
    }
}

pub(super) struct Reservation<'a> {
    pool: &'a Compute,
    pub(super) slots: usize,
    bytes: usize,
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        if self.bytes != 0 {
            self.pool.reserved.fetch_sub(self.bytes, Ordering::Relaxed);
        }
    }
}

pub struct Team<'a, 'p> {
    pub(super) run: &'a mut Simulation<'p>,
    pub(super) workers: Vec<Box<dyn KernelWorker + 'p>>,
    pub(super) width: usize,
    pub(super) views: Vec<Spare>,
    // Drop the permit after all charged storage.
    pub(super) reservation: Reservation<'a>,
}

impl Team<'_, '_> {
    pub fn reserved_bytes(&self) -> usize {
        self.reservation.bytes
    }

    /// Number of independently schedulable partitions, or one for serial.
    pub fn partitions(&self) -> usize {
        self.workers.len().max(1)
    }

    pub fn latest(&self) -> Option<&CommittedBatch> {
        self.run.latest()
    }

    pub fn activate(&mut self, selection: Selection<'_>, order: Order) -> Result<&CommittedBatch, ActivationError> {
        if self.workers.len() < 2 || selection.lane_count() <= self.width {
            return self.run.activate(selection);
        }

        let workers = &mut self.workers;
        let views = &mut self.views;
        let width = self.width;
        let pool = self.reservation.pool;

        self.run.stage_parallel(selection, |batch, out| {
            let blocks = selection.lane_count().div_ceil(width);
            let active = workers.len().min(blocks);

            pool.pool
                .install(|| split(&mut workers[..active], views, batch, out, 0, width, order))
        })
    }
}

pub(super) type Spare = Vec<OutputColumn<'static>>;

// Each leaf has a block view. Each fork lends a pair of views to its children.
// A full binary tree with n leaves has n-1 forks.
pub(super) fn buffers(n: usize) -> usize {
    (3 * n).saturating_sub(2)
}

pub(super) fn per_worker(outputs: usize) -> usize {
    3 * (size_of::<Spare>() + outputs * size_of::<OutputColumn<'static>>())
}

fn range<'a>(out: &'a mut OutputColumn<'_>, r: std::ops::Range<usize>) -> OutputColumn<'a> {
    let values = match &mut out.values {
        Destination::Integer(v) => Destination::Integer(&mut v[r]),
        Destination::Rational(v) => Destination::Rational(&mut v[r]),
        Destination::Boolean(v) => Destination::Boolean(&mut v[r]),
    };

    OutputColumn { root: out.root, values }
}

fn split(
    workers: &mut [Box<dyn KernelWorker + '_>],
    views: &mut [Spare],
    batch: BatchInputs<'_>,
    out: BatchOutputs<'_, '_>,
    offset: usize,
    width: usize,
    order: Order,
) -> Result<(), EvalError> {
    let count = match &out[0].values {
        Destination::Integer(v) => v.len(),
        Destination::Rational(v) => v.len(),
        Destination::Boolean(v) => v.len(),
    };

    if let [worker] = workers {
        let spare = &mut views[0];

        for start in (0..count).step_by(width) {
            let end = start + width.min(count - start);
            let mut block = std::mem::take(spare);

            for column in &mut *out {
                block.push(range(column, start..end));
            }

            let result = evaluate_block(&mut **worker, batch, &mut block, offset + start, end - start);

            *spare = empty(block);
            result?;
        }

        return Ok(());
    }

    let mid = workers.len() / 2;
    let cut = (count.div_ceil(width) / workers.len() * mid + mid.min(count.div_ceil(width) % workers.len())) * width;

    let (a, b) = workers.split_at_mut(mid);

    let (here, rest) = views.split_at_mut(2);

    let (av, bv) = rest.split_at_mut(buffers(mid));

    let mut left = std::mem::take(&mut here[0]);
    let mut right = std::mem::take(&mut here[1]);

    for col in out {
        let root = col.root;

        macro_rules! halve {
            ($v:expr,$kind:ident) => {{
                let (x, y) = $v.split_at_mut(cut);
                left.push(OutputColumn { root, values: Destination::$kind(x) });
                right.push(OutputColumn { root, values: Destination::$kind(y) });
            }};
        }

        match &mut col.values {
            Destination::Integer(v) => halve!(v, Integer),
            Destination::Boolean(v) => halve!(v, Boolean),
            Destination::Rational(v) => halve!(v, Rational),
        }
    }

    let first = || split(a, av, batch, &mut left, offset, width, order);
    let second = || split(b, bv, batch, &mut right, offset + cut, width, order);

    // Evaluate both halves even on failure. Select the earliest logical error.
    let result = match order {
        Order::Forward => {
            let (x, y) = rayon::join(first, second);

            x.and(y)
        }
        Order::Reverse => {
            let (y, x) = rayon::join(second, first);

            x.and(y)
        }
    };

    here[0] = empty(left);
    here[1] = empty(right);

    result
}

// Change only the lifetime of an empty vector, retaining its allocation.
fn empty(mut views: Vec<OutputColumn<'_>>) -> Spare {
    views.clear();

    views.into_iter().map(|_| unreachable!("cleared views")).collect()
}

#[inline]
pub(super) fn evaluate_block(
    worker: &mut dyn KernelWorker,
    batch: BatchInputs<'_>,
    out: BatchOutputs<'_, '_>,
    offset: usize,
    count: usize,
) -> Result<(), EvalError> {
    let selection = match batch.selection {
        Selection::Dense { start, .. } => Selection::Dense {
            start: start.checked_add(offset).ok_or(EvalError::InvalidRow { lane: offset })?,
            count,
        },
        Selection::Sparse(rows) => Selection::Sparse(&rows[offset..offset + count]),
    };

    worker.evaluate(BatchInputs { selection, ..batch }, out).map_err(|e| match e {
        EvalError::InvalidRow { lane } => EvalError::InvalidRow { lane: offset + lane },
        other => other,
    })?;

    // Even an external backend cannot authorize an invalid evidence read.
    let rows = batch.instances.len();

    let invalid = match selection {
        Selection::Dense { start, count } => {
            let valid = rows.saturating_sub(start);

            (valid < count).then_some(valid)
        }
        Selection::Sparse(indices) => indices.iter().position(|&i| i >= rows),
    };

    match invalid {
        Some(i) => Err(EvalError::InvalidRow { lane: offset + i }),
        None => Ok(()),
    }
}
