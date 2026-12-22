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
    /// InvalidRow uses the position in the entire selection.
    Evaluation(EvalError),
}

/// Latest accepted outputs in selection order. The buffers are private
/// to the run, including when another run shares its prepared model.
pub struct CommittedBatch {
    sequence: u64,
    count: usize,
    data: ResultBuffer,
    inputs: InputSnapshot,
}

impl CommittedBatch {
    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    pub fn instances(&self) -> &[InstanceId] {
        &self.data.instances()[..self.count]
    }

    /// Committed inputs in result order, independent of subsequent edits.
    pub fn input(&self, column: ColumnId) -> Option<Column<'_>> {
        self.inputs.column(column)
    }

    pub fn columns(&self) -> impl ExactSizeIterator<Item = (RootId, Column<'_>)> {
        self.data.columns(self.count)
    }

    pub fn column(&self, root: RootId) -> Option<Column<'_>> {
        self.data.column(root, self.count)
    }
}

pub struct Simulation<'model> {
    plan: &'model ExecutionPlan,
    program: &'model dyn PreparedProgram,
    worker: Box<dyn KernelWorker + 'model>,
    population: Population,
    staged: ResultBuffer,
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
            staged,
            committed: CommittedBatch {
                sequence: 0,
                count: 0,
                data,
                inputs,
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
        let count = selection.lane_count();
        let capacity = self.staged.capacity();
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
        let staged = &mut self.staged;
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
                    staged.with_block(offset..end, |ids, outputs| {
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
                        for (i, id) in ids.iter_mut().enumerate() {
                            *id = block
                                .row(i)
                                .and_then(|row| instances.get(row))
                                .copied()
                                .ok_or(EvalError::InvalidRow { lane: offset + i })?;
                        }
                        Ok::<_, EvalError>(())
                    })?;
                }
                Ok(())
            })
            .map_err(ActivationError::Evaluation)?;

        // No fallible work below this point. Only this exchange makes a
        // complete logical batch visible. Old tails stay inaccessible.
        self.committed.inputs.capture(&self.population, selection);
        std::mem::swap(&mut self.committed.data, &mut self.staged);
        self.committed.count = count;
        self.committed.sequence = sequence;
        Ok(&self.committed)
    }
}
