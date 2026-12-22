use std::ops::Range;

use millrace_backend::{BatchOutputs, Column, OutputColumn};
use millrace_core::{InstanceId, RootId};
use millrace_execution_ir::ExecutionPlan;

use crate::column::filled;
use crate::{ColumnData, empty_views};

/// A fixed-capacity selection and one typed destination per output root.
/// The runtime controls which buffer is provisional and which is published.
pub struct ResultBuffer {
    instances: Box<[InstanceId]>,
    columns: Vec<(RootId, ColumnData)>,
    views: Vec<OutputColumn<'static>>,
}

impl ResultBuffer {
    pub fn new(plan: &ExecutionPlan, capacity: usize) -> Option<Self> {
        let instances = filled(capacity, InstanceId(0))?;
        let mut columns = Vec::with_capacity(plan.outputs().len());
        for output in plan.outputs() {
            let ty = plan.steps()[output.step.index()].ty;
            columns.push((output.root, ColumnData::zeroed(ty, capacity)?));
        }
        Some(Self {
            instances,
            views: Vec::with_capacity(columns.len()),
            columns,
        })
    }

    pub fn capacity(&self) -> usize {
        self.instances.len()
    }

    pub fn instances(&self) -> &[InstanceId] {
        &self.instances
    }

    pub fn column(&self, root: RootId, count: usize) -> Option<Column<'_>> {
        if count > self.capacity() {
            return None;
        }
        self.columns
            .iter()
            .find(|(key, _)| *key == root)
            .map(|(_, data)| data.prefix(count))
    }

    pub fn columns(&self, count: usize) -> impl ExactSizeIterator<Item = (RootId, Column<'_>)> {
        assert!(count <= self.capacity());
        self.columns
            .iter()
            .map(move |(root, data)| (*root, data.prefix(count)))
    }

    /// Lend only the current block. A kernel cannot reach other blocks.
    pub fn with_block<R>(
        &mut self,
        range: Range<usize>,
        fill: impl FnOnce(&mut [InstanceId], BatchOutputs<'_, '_>) -> R,
    ) -> R {
        let mut views = std::mem::take(&mut self.views);
        for (root, data) in &mut self.columns {
            views.push(OutputColumn {
                root: *root,
                values: data.destination(range.clone()),
            });
        }
        let result = fill(&mut self.instances[range], &mut views);
        self.views = empty_views(views);
        result
    }
}
