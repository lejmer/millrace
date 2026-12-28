use super::{Batch, Cancellation, ColumnDescriptor, Error, Input, Physical, Reader, decode};
use parquet::file::{metadata::ColumnChunkMetaData, statistics::Statistics};
use std::ops::Range;

/// The event component is invariant across all revisions of a key.
/// Never prune by price, publication time or a predicate on the payload.
pub struct Window {
    events: Range<u64>,
    prune: bool,
}

impl Window {
    pub(super) fn valid(&self) -> bool {
        self.events.start <= self.events.end
    }

    pub fn new(events: Range<u64>) -> Self {
        Self { events, prune: true }
    }

    /// Keep the residual predicate and turn off metadata-based pruning.
    pub fn without_pruning(mut self) -> Self {
        self.prune = false;

        self
    }

    pub(super) fn excludes(&self, chunk: &ColumnChunkMetaData, desc: &ColumnDescriptor) -> bool {
        if !self.prune {
            return false;
        }

        let Some(stats) = chunk.statistics() else {
            return false;
        };

        if stats.is_min_max_deprecated()
            || !stats.min_is_exact()
            || !stats.max_is_exact()
            || (desc.max_def_level() != 0 && stats.null_count_opt() != Some(0))
        {
            return false;
        }

        let pair = match stats {
            Statistics::Int64(s) => s.min_opt().zip(s.max_opt()).map(|(&a, &b)| (a, b)),
            Statistics::Int32(s) => s.min_opt().zip(s.max_opt()).map(|(&a, &b)| (i64::from(a), i64::from(b))),
            _ => None,
        };

        pair.is_some_and(|(lo, hi)| {
            lo >= 0 && lo <= hi && ((hi as u64) < self.events.start || (lo as u64) >= self.events.end)
        })
    }
}

impl Reader for Window {
    fn identity(&self) -> Vec<u8> {
        let mut id = b"parquet.event-window".to_vec();

        id.extend(self.events.start.to_le_bytes());
        id.extend(self.events.end.to_le_bytes());

        id
    }

    fn decode(&self, input: Input, projection: &mut Batch<'_>, stop: &dyn Cancellation) -> Result<(), Error> {
        if self.events.start > self.events.end {
            return Err(Error::Schema);
        }

        decode(input, projection, stop, Some(self), None)
    }
}

pub(super) enum Filter<'a> {
    All,
    Event(&'a Window, &'a mut [u64]),
    Masked(&'a [u64]),
}

impl Filter<'_> {
    pub(super) fn selected(&self, row: usize) -> bool {
        match self {
            Self::Masked(bits) => bits[row / 64] & (1 << (row % 64)) != 0,
            _ => true,
        }
    }

    pub(super) fn keep<T: Physical>(&mut self, row: usize, value: Option<&T>, field: usize) -> Result<bool, Error> {
        match self {
            Self::All => Ok(true),
            Self::Masked(bits) => Ok(bits[row / 64] & (1 << (row % 64)) != 0),
            Self::Event(w, bits) => {
                let tick = value.and_then(Physical::tick).ok_or(Error::Value { field, row })?;

                if !w.events.contains(&tick) {
                    return Ok(false);
                }

                bits[row / 64] |= 1 << (row % 64);

                Ok(true)
            }
        }
    }
}
