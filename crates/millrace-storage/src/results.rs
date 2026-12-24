use std::ops::Range;

use millrace_backend::{BatchOutputs, Column, OutputColumn};
use millrace_core::RootId;
use millrace_execution_ir::ExecutionPlan;

use crate::{ColumnData, empty_views};

fn view_scratch(count: usize) -> Vec<OutputColumn<'static>> {
    if count <= 1 {
        Vec::new()
    } else {
        Vec::with_capacity(count)
    }
}

/// Fixed-capacity typed destinations, one per output root.
/// The runtime controls which buffer is provisional and which is published.
pub struct ResultBuffer {
    capacity: usize,
    columns: Vec<(RootId, ColumnData)>,
    views: Vec<OutputColumn<'static>>,
}

impl ResultBuffer {
    pub fn new(plan: &ExecutionPlan, capacity: usize) -> Option<Self> {
        let mut columns = Vec::with_capacity(plan.outputs().len());
        for output in plan.outputs() {
            let ty = plan.steps()[output.step.index()].ty;
            columns.push((output.root, ColumnData::zeroed(ty, capacity)?));
        }
        Some(Self {
            capacity,
            views: view_scratch(columns.len()),
            columns,
        })
    }

    /// Copy typed storage, reserving fresh block views at the original width.
    pub fn fork(&self) -> Self {
        Self {
            capacity: self.capacity,
            columns: self.columns.clone(),
            views: view_scratch(self.columns.len()),
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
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
        fill: impl FnOnce(BatchOutputs<'_, '_>) -> R,
    ) -> R {
        if let [(root, data)] = self.columns.as_mut_slice() {
            return fill(&mut [OutputColumn {
                root: *root,
                values: data.destination(range),
            }]);
        }
        let mut views = std::mem::take(&mut self.views);
        for (root, data) in &mut self.columns {
            views.push(OutputColumn {
                root: *root,
                values: data.destination(range.clone()),
            });
        }
        let result = fill(&mut views);
        self.views = empty_views(views);
        result
    }
}
