use millrace_backend::{BatchInputs, Column, Destination, EvalError, KernelWorker, PreparedProgram, Selection};
use millrace_core::{ColumnId, InstanceId, RootId};
use millrace_execution_ir::ExecutionPlan;
use millrace_storage::{InputSnapshot, Population, ResultBuffer};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActivationError {
    TooManyLanes {
        requested: usize,
        capacity: usize,
    },
    SequenceExhausted,
    InvalidTrigger,
    /// InvalidRow uses the position in the entire selection.
    Evaluation(EvalError),
}

/// Latest accepted outputs in selection order. The buffers are private
/// to the run, including when another run shares its prepared model.
pub struct CommittedBatch {
    sequence: u64,
    buffers: [ResultBuffer; 2],
    published: usize,
    inputs: InputSnapshot,
}

impl CommittedBatch {
    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    pub fn instances(&self) -> &[InstanceId] {
        self.inputs.instances()
    }

    /// Committed inputs in result order, independent of subsequent edits.
    pub fn input(&self, column: ColumnId) -> Option<Column<'_>> {
        self.inputs.column(column)
    }

    pub(crate) fn inputs(&self) -> impl ExactSizeIterator<Item = (ColumnId, Column<'_>)> {
        self.inputs.columns()
    }

    pub fn columns(&self) -> impl ExactSizeIterator<Item = (RootId, Column<'_>)> {
        self.buffers[self.published].columns(self.instances().len())
    }

    pub fn column(&self, root: RootId) -> Option<Column<'_>> {
        self.buffers[self.published].column(root, self.instances().len())
    }
}

pub struct Simulation<'model> {
    plan: &'model ExecutionPlan,
    program: &'model dyn PreparedProgram,
    worker: Box<dyn KernelWorker + 'model>,
    population: Population,
    committed: CommittedBatch,
}

impl<'model> Simulation<'model> {
    pub(super) fn new(
        plan: &'model ExecutionPlan,
        program: &'model dyn PreparedProgram,
        inputs: InputSnapshot,
        population: Population,
        staged: ResultBuffer,
        data: ResultBuffer,
    ) -> Self {
        Self {
            plan,
            program,
            worker: program.create_worker(),
            population,
            committed: CommittedBatch {
                sequence: 0,
                buffers: [data, staged],
                published: 0,
                inputs,
            },
        }
    }

    /// Current inputs may differ from the frozen publication after edits.
    /// Keep both, but never inherit worker scratch or provisional outputs.
    pub(crate) fn fork(&self) -> Self {
        let committed = &self.committed;
        let latest = &committed.buffers[committed.published];
        let staged = ResultBuffer::new(self.plan, latest.capacity()).expect("validated capacity");

        Self {
            plan: self.plan,
            program: self.program,
            worker: self.program.create_worker(),
            population: self.population.fork(),
            committed: CommittedBatch {
                sequence: committed.sequence,
                buffers: [latest.fork(), staged],
                published: 0,
                inputs: committed.inputs.clone(),
            },
        }
    }

    pub fn plan(&self) -> &ExecutionPlan {
        self.plan
    }

    pub fn population(&self) -> &Population {
        &self.population
    }

    pub fn input_mut(&mut self, column: ColumnId) -> Option<Destination<'_>> {
        if self
            .plan
            .check()
            .is_some_and(|check| check.reads.iter().any(|r| r.column == column && r.source.is_derived()))
        {
            return None;
        }

        self.population.column_mut(column)
    }

    pub fn latest(&self) -> Option<&CommittedBatch> {
        (self.committed.sequence != 0).then_some(&self.committed)
    }

    /// Rebuild numerical scratch without changing the state of the run.
    pub fn reset_worker(&mut self) {
        self.worker = self.program.create_worker();
    }

    /// Each selected position requests one evaluation. Empty batches
    /// commit an empty result without calling the worker.
    pub fn activate(&mut self, selection: Selection<'_>) -> Result<&CommittedBatch, ActivationError> {
        if self.plan.check().is_some() {
            return Err(ActivationError::InvalidTrigger);
        }

        Ok(self.stage(selection)?.commit())
    }

    #[inline]
    pub(crate) fn stage<'run, 'rows>(
        &'run mut self,
        selection: Selection<'rows>,
    ) -> Result<StagedActivation<'run, 'rows>, ActivationError> {
        let sequence = self.evaluate(selection)?;

        Ok(StagedActivation {
            population: &self.population,
            committed: &mut self.committed,
            selection,
            sequence,
        })
    }

    /// The inbox has one delivery and the plan has one authorised reader.
    /// No fallible work follows publication. On failure restore working
    /// observations from frozen evidence, including the initial empty cut.
    #[inline]
    pub(crate) fn observe(&mut self, balances: &[i64], amount: i64) -> Result<&CommittedBatch, ActivationError> {
        let check = self.plan.check().expect("scheduled check");
        let selection = Selection::Dense { start: 0, count: 1 };

        let load = |population: &mut Population, previous: Option<&CommittedBatch>| {
            for (i, read) in check.reads.iter().enumerate() {
                if !read.source.is_derived() {
                    continue;
                }

                let value = population.single_integer_mut(i, read.column).expect("bound money column");

                *value = match previous {
                    None => read.account.map_or(amount, |a| balances[a.index()]),
                    Some(batch) if batch.sequence() == 0 => 0,
                    Some(batch) => {
                        let Some(Column::Integer([v])) = batch.input(read.column) else {
                            unreachable!("committed money column")
                        };

                        *v
                    }
                };
            }
        };

        load(&mut self.population, None);

        let sequence = self
            .evaluate(selection)
            .inspect_err(|_| load(&mut self.population, Some(&self.committed)))?;

        Ok(StagedActivation {
            population: &self.population,
            committed: &mut self.committed,
            selection,
            sequence,
        }
        .commit())
    }

    /// Small calls reuse the existing serial worker. Additional scratch lives
    /// only for this team's lifetime and cannot outlive the prepared program.
    pub fn parallel<'a>(
        &'a mut self,
        pool: &'a crate::parallel::Compute,
        extra_bytes: usize,
    ) -> crate::parallel::Team<'a, 'model> {
        self.partitioned(pool, extra_bytes, pool.workers())
    }

    /// For uneven guard costs, offer more independent chunks than pool
    /// threads. Each additional chunk must fit both scratch budgets.
    pub fn partitioned<'a>(
        &'a mut self,
        pool: &'a crate::parallel::Compute,
        extra_bytes: usize,
        max_partitions: usize,
    ) -> crate::parallel::Team<'a, 'model> {
        let layout = self.program.scratch_layout();
        let width = layout.max_lanes.get();
        let blocks = self.committed.buffers[0].capacity().div_ceil(width);
        let outputs = self.plan.outputs().len();
        let per_worker = layout.bytes.saturating_add(crate::parallel::per_worker(outputs));
        let reservation = pool.reserve(max_partitions.min(blocks), per_worker, extra_bytes);
        let workers: Vec<_> = (0..reservation.slots).map(|_| self.program.create_worker()).collect();

        let views = (0..crate::parallel::buffers(workers.len()))
            .map(|_| Vec::with_capacity(outputs))
            .collect();

        crate::parallel::Team { run: self, reservation, width, workers, views }
    }

    pub(super) fn stage_parallel(
        &mut self,
        selection: Selection<'_>,
        evaluate: impl FnOnce(BatchInputs<'_>, millrace_backend::BatchOutputs<'_, '_>) -> Result<(), EvalError>,
    ) -> Result<&CommittedBatch, ActivationError> {
        if self.plan.check().is_some() {
            return Err(ActivationError::InvalidTrigger);
        }

        let sequence = self.next_sequence(selection)?;
        let staged = &mut self.committed.buffers[self.committed.published ^ 1];

        self.population
            .with_inputs(|instances, columns| {
                staged.with_block(0..selection.lane_count(), |outputs| {
                    evaluate(BatchInputs { instances, columns, selection }, outputs)
                })
            })
            .map_err(ActivationError::Evaluation)?;

        Ok(StagedActivation {
            population: &self.population,
            committed: &mut self.committed,
            selection,
            sequence,
        }
        .commit())
    }

    fn next_sequence(&self, selection: Selection<'_>) -> Result<u64, ActivationError> {
        let count = selection.lane_count();
        let capacity = self.committed.buffers[0].capacity();

        if count > capacity {
            return Err(ActivationError::TooManyLanes { requested: count, capacity });
        }

        self.committed.sequence.checked_add(1).ok_or(ActivationError::SequenceExhausted)
    }

    fn evaluate(&mut self, selection: Selection<'_>) -> Result<u64, ActivationError> {
        let sequence = self.next_sequence(selection)?;
        let count = selection.lane_count();
        let staged = &mut self.committed.buffers[self.committed.published ^ 1];
        let width = self.program.scratch_layout().max_lanes.get();
        let worker = &mut *self.worker;

        self.population
            .with_inputs(|instances, columns| {
                let batch = BatchInputs { instances, columns, selection };

                for offset in (0..count).step_by(width) {
                    let end = offset + width.min(count - offset);

                    staged.with_block(offset..end, |outputs| {
                        crate::parallel::evaluate_block(worker, batch, outputs, offset, end - offset)
                    })?;
                }

                Ok(())
            })
            .map_err(ActivationError::Evaluation)?;

        Ok(sequence)
    }
}

/// Keep the selected rows and inputs frozen until publication. Dropping
/// this borrow leaves the previous evidence and result buffers untouched.
pub(crate) struct StagedActivation<'run, 'rows> {
    population: &'run Population,
    committed: &'run mut CommittedBatch,
    selection: Selection<'rows>,
    sequence: u64,
}

impl<'run> StagedActivation<'run, '_> {
    #[inline]
    pub(crate) fn commit(self) -> &'run CommittedBatch {
        self.committed.inputs.capture(self.population, self.selection);
        self.committed.published ^= 1;
        self.committed.sequence = self.sequence;

        self.committed
    }
}
