use super::{Checkpoint, CheckpointError};
use crate::{CommittedBatch, Simulation};
use millrace_backend::{Column, Destination, Selection};
use millrace_core::ColumnId;
use millrace_numerics::Rational;
use millrace_symbols::{NumberDomain, ScalarValue, ValueType};

type Result<T> = std::result::Result<T, CheckpointError>;
const EDIT: u8 = 1;
const DENSE: u8 = 0x80;
const CHECK: u8 = 2;
const JOINT: u8 = 3;

pub(super) struct Journal {
    prefix: Option<Checkpoint>,
    suffix: Vec<u8>,
    limit: usize,
    output_words: usize,
}

impl Journal {
    pub fn new(
        prefix: Option<Checkpoint>,
        limit: usize,
        kernel: Option<super::NumericalBinding<'_>>,
    ) -> Result<Self> {
        let mut suffix = Vec::new();
        suffix
            .try_reserve_exact(limit)
            .map_err(|_| CheckpointError::Capacity)?;
        let mut output_words = 0;
        if let Some(binding) = kernel {
            let plan = binding.model.plan();
            for output in plan.outputs() {
                output_words += match plan.steps()[output.step.index()].ty {
                    ValueType::Quantity(q) if q.domain == NumberDomain::Rational => 2,
                    _ => 1,
                };
            }
        }
        Ok(Self {
            output_words,
            prefix,
            suffix,
            limit,
        })
    }
    pub fn parts(&self) -> [&[u8]; 2] {
        [
            self.prefix.as_ref().map_or(&[], Checkpoint::commands),
            &self.suffix,
        ]
    }

    /// Only a live, shared allocation proves which cut the suffix follows.
    /// Independently decoded bytes take the full replay path.
    pub(super) fn suffix_after(&self, cut: &Checkpoint) -> Option<&[u8]> {
        let prefix = self.prefix.as_ref()?;
        std::ptr::eq(prefix.as_bytes(), cut.as_bytes()).then_some(&self.suffix)
    }

    fn require(&self, bytes: usize) -> Result<()> {
        if bytes > self.limit - self.suffix.len() {
            return Err(CheckpointError::Capacity);
        }
        Ok(())
    }

    pub fn edit(
        &mut self,
        simulation: &mut Option<Simulation<'_>>,
        sequence: u64,
        column: ColumnId,
        row: usize,
        value: ScalarValue,
    ) -> Result<()> {
        let sim = simulation.as_mut().ok_or(CheckpointError::MissingKernel)?;
        let (tag, x, y) = match value {
            ScalarValue::Integer(v) => (1, v, 0),
            ScalarValue::Boolean(v) => (2, i64::from(v), 0),
            ScalarValue::Ratio {
                numerator,
                denominator,
            } => (3, numerator, denominator),
        };
        let row_id = sim
            .population()
            .instances()
            .get(row)
            .ok_or(CheckpointError::InvalidEdit { column, row })?
            .0;
        let fields = [sequence, column.0, row as u64, row_id];
        let size = fields.into_iter().map(encoded_len).sum::<usize>()
            + 2
            + 8
            + if tag == 3 { 8 } else { 0 };
        self.require(size)?;
        apply(sim, column, row, value)?;
        let out = &mut self.suffix;
        compact(out, sequence);
        out.push(EDIT);
        compact(out, column.0);
        compact(out, row as u64);
        compact(out, row_id);
        out.push(tag);
        put(out, x as u64);
        if tag == 3 {
            put(out, y as u64);
        }
        Ok(())
    }

    pub fn check_space(&self, sequence: u64, selection: Selection<'_>) -> Result<()> {
        let count = selection.lane_count();
        let header = encoded_len(sequence) + 1 + encoded_len(count as u64);
        // A dense range is pinned by the initial ordered roster. Sparse
        // positions can repeat, so preserve each index and stable ID.
        let selection_bytes = match selection {
            Selection::Dense { start, .. } => encoded_len(start as u64),
            Selection::Sparse(rows) => rows
                .len()
                .checked_mul(16)
                .ok_or(CheckpointError::Capacity)?,
        };
        let bytes = count
            .checked_mul(self.output_words)
            .and_then(|n| n.checked_mul(8))
            .and_then(|n| n.checked_add(header))
            .and_then(|n| n.checked_add(selection_bytes))
            .ok_or(CheckpointError::Capacity)?;
        self.require(bytes)
    }

    // Space was checked before publication. No callbacks or heap growth.
    pub fn record(
        &mut self,
        seq: u64,
        joint: bool,
        selection: Selection<'_>,
        batch: &CommittedBatch,
    ) {
        let out = &mut self.suffix;
        compact(out, seq);
        let tag = if joint { JOINT } else { CHECK };
        match selection {
            Selection::Dense { start, count } => {
                out.push(tag | DENSE);
                compact(out, count as u64);
                compact(out, start as u64);
            }
            Selection::Sparse(rows) => {
                out.push(tag);
                compact(out, rows.len() as u64);
                for (&row, id) in rows.iter().zip(batch.instances()) {
                    put(out, row as u64);
                    put(out, id.0);
                }
            }
        }
        output_words(batch, |v| {
            put(out, v);
            Ok(())
        })
        .expect("reserved result space");
    }
}

pub(super) fn put(out: &mut Vec<u8>, n: u64) {
    out.extend_from_slice(&n.to_le_bytes());
}

fn apply(sim: &mut Simulation<'_>, column: ColumnId, row: usize, value: ScalarValue) -> Result<()> {
    let bad = CheckpointError::InvalidEdit { column, row };
    if row >= sim.population().instances().len() {
        return Err(bad);
    }
    match (sim.input_mut(column), value) {
        (Some(Destination::Integer(v)), ScalarValue::Integer(x)) => v[row] = x,
        (Some(Destination::Boolean(v)), ScalarValue::Boolean(x)) => v[row] = x,
        (
            Some(Destination::Rational(v)),
            ScalarValue::Ratio {
                numerator,
                denominator,
            },
        ) => {
            v[row] = Rational::new(numerator, denominator).map_err(|_| bad)?;
        }
        _ => return Err(bad),
    }
    Ok(())
}

fn output_words(batch: &CommittedBatch, mut word: impl FnMut(u64) -> Result<()>) -> Result<()> {
    for (_, values) in batch.columns() {
        match values {
            Column::Boolean(v) => {
                for &x in v {
                    word(x.into())?;
                }
            }
            Column::Integer(v) => {
                for &x in v {
                    word(x as u64)?;
                }
            }
            Column::Rational(v) => {
                for &x in v {
                    word(x.numerator() as u64)?;
                    word(x.denominator() as u64)?;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn take_word(bytes: &mut &[u8]) -> Result<u64> {
    let (raw, rest) = bytes
        .split_first_chunk::<8>()
        .ok_or(CheckpointError::Format("truncated word"))?;
    *bytes = rest;
    Ok(u64::from_le_bytes(*raw))
}

fn byte(bytes: &mut &[u8]) -> Result<u8> {
    bytes
        .split_off_first()
        .copied()
        .ok_or(CheckpointError::Format("truncated tag"))
}
// Unsigned LEB128. Reject overlong and overflowing representations.
fn encoded_len(n: u64) -> usize {
    ((64 - n.leading_zeros()).max(1) as usize).div_ceil(7)
}
fn compact(out: &mut Vec<u8>, mut n: u64) {
    while n >= 128 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}
fn number(input: &mut &[u8]) -> Result<u64> {
    let mut n = 0;
    for shift in (0..64).step_by(7) {
        let b = byte(input)?;
        if (shift == 63 && b > 1) || (shift > 0 && b == 0) {
            return Err(CheckpointError::Format("noncanonical integer"));
        }
        n |= u64::from(b & 127) << shift;
        if b < 128 {
            return Ok(n);
        }
    }
    Err(CheckpointError::Format("integer overflow"))
}
fn index(bytes: &mut &[u8]) -> Result<usize> {
    usize::try_from(number(bytes)?).map_err(|_| CheckpointError::Format("index"))
}

pub(super) enum Action {
    Settlement,
    Numerical {
        joint: bool,
        dense: Option<(usize, usize)>,
    },
    End,
}

pub(super) struct Commands<'a> {
    current: &'a [u8],
    next: &'a [u8],
}

impl<'a> Commands<'a> {
    pub fn new([current, next]: [&'a [u8]; 2]) -> Self {
        Self { current, next }
    }

    /// Fill gaps with deterministic calendar work. At each boundary consume
    /// recorded edits before the next joint or independent numerical commit.
    pub fn action(
        &mut self,
        seq: u64,
        end: u64,
        simulation: &mut Option<Simulation<'_>>,
        capacity: usize,
        rows: &mut Vec<usize>,
    ) -> Result<Action> {
        loop {
            if self.current.is_empty() {
                self.current = std::mem::take(&mut self.next);
            }
            if self.current.is_empty() {
                return Ok(if seq == end {
                    Action::End
                } else {
                    Action::Settlement
                });
            }
            let mut input = self.current;
            let at = number(&mut input)?;
            if at < seq || at > end {
                return Err(CheckpointError::Format("command order"));
            }
            if at > seq {
                return Ok(Action::Settlement);
            }
            let sim = simulation.as_mut().ok_or(CheckpointError::MissingKernel)?;
            let tag = byte(&mut input)?;
            let dense = tag & DENSE != 0;
            match tag & !DENSE {
                EDIT if !dense => {
                    let col = ColumnId(number(&mut input)?);
                    let row = index(&mut input)?;
                    verify_id(sim, row, number(&mut input)?)?;
                    let kind = byte(&mut input)?;
                    let x = take_word(&mut input)? as i64;
                    let y = if kind == 3 {
                        take_word(&mut input)? as i64
                    } else {
                        0
                    };
                    let value = match (kind, x, y) {
                        (1, _, 0) => ScalarValue::Integer(x),
                        (2, 0..=1, 0) => ScalarValue::Boolean(x != 0),
                        (3, _, _) => ScalarValue::Ratio {
                            numerator: x,
                            denominator: y,
                        },
                        _ => return Err(CheckpointError::Format("scalar")),
                    };
                    apply(sim, col, row, value)?;
                    self.current = input;
                }
                CHECK | JOINT => {
                    let count = index(&mut input)?;
                    let joint = tag & !DENSE == JOINT;
                    if count > capacity || (joint && seq == end) {
                        return Err(CheckpointError::Format("selection"));
                    }
                    let range = if dense {
                        Some((index(&mut input)?, count))
                    } else {
                        if count > input.len() / 16 {
                            return Err(CheckpointError::Format("sparse length"));
                        }
                        rows.clear();
                        rows.try_reserve(count)
                            .map_err(|_| CheckpointError::Capacity)?;
                        for _ in 0..count {
                            let row = usize::try_from(take_word(&mut input)?)
                                .map_err(|_| CheckpointError::Format("row"))?;
                            verify_id(sim, row, take_word(&mut input)?)?;
                            rows.push(row);
                        }
                        None
                    };
                    self.current = input;
                    return Ok(Action::Numerical {
                        joint,
                        dense: range,
                    });
                }
                _ => return Err(CheckpointError::Format("command")),
            }
        }
    }
    pub fn verify(&mut self, batch: &CommittedBatch) -> Result<()> {
        output_words(batch, |expected| {
            if take_word(&mut self.current)? != expected {
                return Err(CheckpointError::Evidence {
                    sequence: batch.sequence(),
                });
            }
            Ok(())
        })
    }
}

fn verify_id(sim: &Simulation<'_>, row: usize, id: u64) -> Result<()> {
    if sim.population().instances().get(row).map(|id| id.0) != Some(id) {
        return Err(CheckpointError::Format("instance identity"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{compact, encoded_len, number};
    #[test]
    fn bounded_canonical_integers_include_the_largest_identity() {
        for value in [0, 1, 127, 128, 16383, 16384, u64::MAX] {
            let mut bytes = Vec::new();
            compact(&mut bytes, value);
            assert_eq!(encoded_len(value), bytes.len());
            assert_eq!(number(&mut bytes.as_slice()).unwrap(), value);
            bytes.pop();
            assert!(number(&mut bytes.as_slice()).is_err());
        }
        for mut bytes in [&[128, 0][..], &[255; 10], &[128; 11]] {
            assert!(number(&mut bytes).is_err());
        }
    }
}
