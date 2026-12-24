use std::collections::BTreeMap;

use millrace_backend::{Column, Destination, InputColumn, Selection};
use millrace_core::{ColumnId, InstanceId};
use millrace_execution_ir::ExecutionPlan;
use millrace_symbols::BindingSource;

use crate::{ColumnData, column::filled, empty_views};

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

// Small activations can borrow their column views on the stack.
const INLINE_COLUMNS: usize = 4;
fn view_scratch(count: usize) -> Vec<InputColumn<'static>> {
    if count <= INLINE_COLUMNS {
        Vec::new()
    } else {
        Vec::with_capacity(count)
    }
}

/// Fixed row identities and columns in the plan's first-use order.
pub struct Population {
    instances: Box<[InstanceId]>,
    columns: Vec<(ColumnId, ColumnData)>,
    views: Vec<InputColumn<'static>>,
}

impl Population {
    /// Preserve checked column order and reserve independent view scratch.
    pub fn fork(&self) -> Self {
        Self {
            instances: self.instances.clone(),
            columns: self.columns.clone(),
            views: view_scratch(self.columns.len()),
        }
    }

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
            if supplied.insert(id, Some(values)).is_some() {
                return Err(PopulationError::DuplicateColumn(id));
            }
        }
        let mut ordered = Vec::with_capacity(supplied.len());
        for input in plan.inputs() {
            let BindingSource::Column(id) = input.binding.source else {
                continue;
            };
            // A consumed entry is a repeated binding to the same column.
            let Some(values) = supplied
                .get_mut(&id)
                .ok_or(PopulationError::MissingColumn(id))?
                .take()
            else {
                continue;
            };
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
        if let Some((&id, _)) = supplied.iter().find(|(_, value)| value.is_some()) {
            return Err(PopulationError::UnexpectedColumn(id));
        }
        Ok(Self {
            instances: instances.into_boxed_slice(),
            views: view_scratch(ordered.len()),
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
    #[inline]
    pub fn column_mut(&mut self, id: ColumnId) -> Option<Destination<'_>> {
        let (_, data) = self.columns.iter_mut().find(|(key, _)| *key == id)?;
        Some(data.destination(0..data.len()))
    }

    /// One-reader observation. The position is in plan first-use order.
    #[inline]
    pub fn single_integer_mut(&mut self, slot: usize, id: ColumnId) -> Option<&mut i64> {
        let (key, ColumnData::Integer(data)) = self.columns.get_mut(slot)? else {
            return None;
        };
        let [value] = data.as_mut() else { return None };
        (*key == id).then_some(value)
    }

    /// One preallocated copy of the inputs behind the latest commit.
    pub fn snapshot_buffer(&self, capacity: usize) -> Option<InputSnapshot> {
        let mut columns = Vec::with_capacity(self.columns.len());
        for (index, (id, values)) in self.columns.iter().enumerate() {
            let buffer = match values {
                ColumnData::Integer(_) => ColumnData::Integer(filled(capacity, 0)?),
                ColumnData::Rational(_) => ColumnData::Rational(filled(capacity, 0.into())?),
                ColumnData::Boolean(_) => ColumnData::Boolean(filled(capacity, false)?),
            };
            columns.push((*id, index, buffer));
        }
        columns.sort_unstable_by_key(|entry| entry.0);
        Some(InputSnapshot {
            instances: filled(capacity, InstanceId(0))?,
            columns,
            count: 0,
        })
    }

    /// Lend the same immutable snapshot to all calls in one activation.
    pub fn with_inputs<R>(
        &mut self,
        use_views: impl FnOnce(&[InstanceId], &[InputColumn<'_>]) -> R,
    ) -> R {
        if self.columns.len() <= INLINE_COLUMNS {
            let mut views = [InputColumn {
                id: ColumnId(0),
                values: Column::Boolean(&[]),
            }; INLINE_COLUMNS];
            for (dst, (id, data)) in views.iter_mut().zip(&self.columns) {
                *dst = InputColumn {
                    id: *id,
                    values: data.values(),
                };
            }
            return use_views(&self.instances, &views[..self.columns.len()]);
        }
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

#[derive(Clone)]
pub struct InputSnapshot {
    instances: Box<[InstanceId]>,
    columns: Vec<(ColumnId, usize, ColumnData)>,
    count: usize,
}

impl InputSnapshot {
    pub fn instances(&self) -> &[InstanceId] {
        &self.instances[..self.count]
    }

    /// Frozen inputs in stable column order, including runtime observations.
    pub fn columns(&self) -> impl ExactSizeIterator<Item = (ColumnId, Column<'_>)> {
        self.columns
            .iter()
            .map(|(id, _, data)| (*id, data.prefix(self.count)))
    }

    /// Called only after the worker has validated every row and the run
    /// has checked capacity. No second provisional snapshot is necessary.
    #[inline]
    pub fn capture(&mut self, population: &Population, selection: Selection<'_>) {
        assert_eq!(self.columns.len(), population.columns.len());
        gather(&mut self.instances, population.instances(), selection);
        for (key, index, dst) in &mut self.columns {
            let (id, src) = &population.columns[*index];
            assert_eq!(key, id);
            match (dst, src) {
                (ColumnData::Integer(a), ColumnData::Integer(b)) => gather(a, b, selection),
                (ColumnData::Rational(a), ColumnData::Rational(b)) => gather(a, b, selection),
                (ColumnData::Boolean(a), ColumnData::Boolean(b)) => gather(a, b, selection),
                _ => unreachable!("snapshot allocated from the bound population"),
            }
        }
        self.count = selection.lane_count();
    }

    pub fn column(&self, id: ColumnId) -> Option<Column<'_>> {
        let index = self
            .columns
            .binary_search_by_key(&id, |entry| entry.0)
            .ok()?;
        Some(self.columns[index].2.prefix(self.count))
    }
}

fn gather<T: Copy>(dst: &mut [T], src: &[T], selection: Selection<'_>) {
    match selection {
        Selection::Dense { count: 0, .. } => {}
        Selection::Dense { start, count: 1 } => dst[0] = src[start],
        Selection::Dense { start, count } => {
            dst[..count].copy_from_slice(&src[start..start + count])
        }
        Selection::Sparse(rows) => {
            for (slot, &row) in dst[..rows.len()].iter_mut().zip(rows) {
                *slot = src[row];
            }
        }
    }
}
