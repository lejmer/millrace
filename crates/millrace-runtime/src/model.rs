use millrace_backend::{Backend, PrepareError, PreparedProgram, ScratchLayout, Target};
use millrace_core::{ColumnId, InstanceId};
use millrace_execution_ir::ExecutionPlan;
use millrace_storage::{ColumnData, Population, PopulationError, ResultBuffer};

use crate::Simulation;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunError {
    Population(PopulationError),
    RequiresSettlement,
    Capacity { requested: usize },
}

/// Immutable kernel preparation shared by any number of runs.
pub struct PreparedModel<'plan> {
    plan: &'plan ExecutionPlan,
    program: Box<dyn PreparedProgram + 'plan>,
}

impl<'plan> PreparedModel<'plan> {
    pub fn prepare(
        plan: &'plan ExecutionPlan,
        backend: &dyn Backend,
        target: Target,
    ) -> Result<Self, PrepareError> {
        Ok(Self {
            plan,
            program: backend.prepare(plan, target)?,
        })
    }

    pub fn plan(&self) -> &'plan ExecutionPlan {
        self.plan
    }

    pub fn scratch_layout(&self) -> ScratchLayout {
        self.program.scratch_layout()
    }

    /// The logical capacity is independent of the worker width and population size.
    pub fn start(
        &self,
        instances: Vec<InstanceId>,
        columns: impl IntoIterator<Item = (ColumnId, ColumnData)>,
        capacity: usize,
    ) -> Result<Simulation<'_>, RunError> {
        if self.plan.check().is_some() {
            return Err(RunError::RequiresSettlement);
        }
        self.start_bound(instances, columns, capacity)
    }

    pub(crate) fn start_bound(
        &self,
        instances: Vec<InstanceId>,
        columns: impl IntoIterator<Item = (ColumnId, ColumnData)>,
        capacity: usize,
    ) -> Result<Simulation<'_>, RunError> {
        let population =
            Population::new(self.plan, instances, columns).map_err(RunError::Population)?;
        let buffer = || {
            ResultBuffer::new(self.plan, capacity).ok_or(RunError::Capacity {
                requested: capacity,
            })
        };
        Ok(Simulation::new(
            self.plan,
            &*self.program,
            population
                .snapshot_buffer(capacity)
                .ok_or(RunError::Capacity {
                    requested: capacity,
                })?,
            population,
            buffer()?,
            buffer()?,
        ))
    }
}
