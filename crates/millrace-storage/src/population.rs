use std::collections::{BTreeMap, BTreeSet};

use millrace_backend::{Column, Destination, InputColumn};
use millrace_core::{ColumnId, InstanceId};
use millrace_execution_ir::ExecutionPlan;
use millrace_symbols::BindingSource;

use crate::{ColumnData, empty_views};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PopulationError {
    DuplicateInstance(InstanceId),
    DuplicateColumn(ColumnId),
    MissingColumn(ColumnId),
    UnexpectedColumn(ColumnId),
    WrongType(ColumnId),
    WrongLength {
        column: ColumnId,
        expected: usize,
        actual: usize,
    },
}

/// Fixed row identities and columns in the plan's first-use order.
pub struct Population {
    instances: Box<[InstanceId]>,
    columns: Vec<(ColumnId, ColumnData)>,
    views: Vec<InputColumn<'static>>,
}

impl Population {
    /// Bind columns once, by identity. Values are checked only when selected.
    pub fn new(
        plan: &ExecutionPlan,
        instances: Vec<InstanceId>,
        columns: impl IntoIterator<Item = (ColumnId, ColumnData)>,
    ) -> Result<Self, PopulationError> {
        if !instances.windows(2).all(|pair| pair[0] < pair[1]) {
            let mut sorted = instances.clone();
            sorted.sort_unstable();
            if let Some(pair) = sorted.windows(2).find(|pair| pair[0] == pair[1]) {
                return Err(PopulationError::DuplicateInstance(pair[0]));
            }
        }
        let mut supplied = BTreeMap::new();
        for (id, values) in columns {
            if supplied.insert(id, values).is_some() {
                return Err(PopulationError::DuplicateColumn(id));
            }
        }
        let mut ordered = Vec::with_capacity(supplied.len());
        let mut seen = BTreeSet::new();
        for input in plan.inputs() {
            let BindingSource::Column(id) = input.binding.source else {
                continue;
            };
            if !seen.insert(id) {
                continue;
            }
            let values = supplied
                .remove(&id)
                .ok_or(PopulationError::MissingColumn(id))?;
            if !values.compatible(input.binding.ty) {
                return Err(PopulationError::WrongType(id));
            }
            if values.len() != instances.len() {
                return Err(PopulationError::WrongLength {
                    column: id,
                    expected: instances.len(),
                    actual: values.len(),
                });
            }
            ordered.push((id, values));
        }
        if let Some((&id, _)) = supplied.first_key_value() {
            return Err(PopulationError::UnexpectedColumn(id));
        }
        Ok(Self {
            instances: instances.into_boxed_slice(),
            views: Vec::with_capacity(ordered.len()),
            columns: ordered,
        })
    }

    pub fn instances(&self) -> &[InstanceId] {
        &self.instances
    }

    pub fn column(&self, id: ColumnId) -> Option<Column<'_>> {
        self.columns
            .iter()
            .find(|(key, _)| *key == id)
            .map(|(_, data)| data.values())
    }

    /// The caller can change values between activations, never the shape or IDs.
    pub fn column_mut(&mut self, id: ColumnId) -> Option<Destination<'_>> {
        let (_, data) = self.columns.iter_mut().find(|(key, _)| *key == id)?;
        Some(data.destination(0..data.len()))
    }

    /// Lend the same immutable snapshot to all calls in one activation.
    pub fn with_inputs<R>(
        &mut self,
        use_views: impl FnOnce(&[InstanceId], &[InputColumn<'_>]) -> R,
    ) -> R {
        let mut views = std::mem::take(&mut self.views);
        for (id, data) in &self.columns {
            views.push(InputColumn {
                id: *id,
                values: data.values(),
            });
        }
        let result = use_views(&self.instances, &views);
        self.views = empty_views(views);
        result
    }
}
