use millrace_core::{ColumnId, InstanceId, RootId};
use millrace_numerics::Rational;

#[derive(Clone, Copy, Debug)]
pub enum Selection<'a> {
    Dense {
        start: usize,
        count: usize,
    },
    Sparse(&'a [usize]),
}

impl Selection<'_> {
    pub fn lane_count(self) -> usize {
        match self {
            Self::Dense { count, .. } => count,
            Self::Sparse(rows) => rows.len(),
        }
    }

    pub fn row(self, lane: usize) -> Option<usize> {
        match self {
            Self::Dense { start, count } => start.checked_add(lane).filter(|_| lane < count),
            Self::Sparse(rows) => rows.get(lane).copied(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Column<'a> {
    Boolean(&'a [bool]),
    Integer(&'a [i64]),
    Rational(&'a [Rational]),
}

#[derive(Clone, Copy, Debug)]
pub struct InputColumn<'a> {
    pub id: ColumnId,
    pub values: Column<'a>,
}

/// Columns follow first occurrence in plan input order. Repeated column
/// references share one view. Fixed bindings come directly from the plan.
#[derive(Clone, Copy, Debug)]
pub struct BatchInputs<'a> {
    pub instances: &'a [InstanceId],
    pub columns: &'a [InputColumn<'a>],
    pub selection: Selection<'a>,
}

pub enum Destination<'a> {
    Boolean(&'a mut [bool]),
    Integer(&'a mut [i64]),
    Rational(&'a mut [Rational]),
}

pub struct OutputColumn<'a> {
    pub root: RootId,
    pub values: Destination<'a>,
}

/// Destinations follow plan output order. Only the selected prefix is written.
pub type BatchOutputs<'call, 'storage> = &'call mut [OutputColumn<'storage>];
