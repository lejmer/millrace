use millrace_backend::{
    BatchInputs, Column, Destination, EvalError, KernelWorker, PreparedProgram, Selection,
};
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
        if self.plan.check().is_some_and(|check| {
            check
                .reads
                .iter()
                .any(|r| r.column == column && r.source.is_derived())
        }) {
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
    pub fn activate(
        &mut self,
        selection: Selection<'_>,
    ) -> Result<&CommittedBatch, ActivationError> {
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
    pub(crate) fn observe(
        &mut self,
        balances: &[i64],
        amount: i64,
    ) -> Result<&CommittedBatch, ActivationError> {
        let check = self.plan.check().expect("scheduled check");
        let selection = Selection::Dense { start: 0, count: 1 };
        let load = |population: &mut Population, previous: Option<&CommittedBatch>| {
            for (i, read) in check.reads.iter().enumerate() {
                if !read.source.is_derived() {
                    continue;
                }
                let value = population
                    .single_integer_mut(i, read.column)
                    .expect("bound money column");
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

    fn evaluate(&mut self, selection: Selection<'_>) -> Result<u64, ActivationError> {
        let count = selection.lane_count();
        let staged = &mut self.committed.buffers[self.committed.published ^ 1];
        let capacity = staged.capacity();
        if count > capacity {
            return Err(ActivationError::TooManyLanes {
                requested: count,
                capacity,
            });
        }
        let sequence = self
            .committed
            .sequence
            .checked_add(1)
            .ok_or(ActivationError::SequenceExhausted)?;
        let width = self.program.scratch_layout().max_lanes.get();
        let worker = &mut self.worker;
        self.population
            .with_inputs(|instances, columns| {
                for offset in (0..count).step_by(width) {
                    let end = offset + width.min(count - offset);
                    let block = match selection {
                        Selection::Dense { start, .. } => Selection::Dense {
                            start: start
                                .checked_add(offset)
                                .ok_or(EvalError::InvalidRow { lane: offset })?,
                            count: end - offset,
                        },
                        Selection::Sparse(rows) => Selection::Sparse(&rows[offset..end]),
                    };
                    staged.with_block(offset..end, |outputs| {
                        let batch = BatchInputs {
                            instances,
                            columns,
                            selection: block,
                        };
                        worker
                            .evaluate(batch, outputs)
                            .map_err(|error| match error {
                                EvalError::InvalidRow { lane } => EvalError::InvalidRow {
                                    lane: offset + lane,
                                },
                                other => other,
                            })?;
                        // A backend cannot authorise an invalid evidence read.
                        // Check after evaluation to preserve error precedence.
                        let rows = instances.len();
                        let invalid = match block {
                            Selection::Dense { start, count } => {
                                let valid = rows.saturating_sub(start);
                                (valid < count).then_some(valid)
                            }
                            Selection::Sparse(indices) => indices.iter().position(|&i| i >= rows),
                        };
                        if let Some(i) = invalid {
                            return Err(EvalError::InvalidRow { lane: offset + i });
                        }
                        Ok::<_, EvalError>(())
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
        self.committed
            .inputs
            .capture(self.population, self.selection);
        self.committed.published ^= 1;
        self.committed.sequence = self.sequence;
        self.committed
    }
}
