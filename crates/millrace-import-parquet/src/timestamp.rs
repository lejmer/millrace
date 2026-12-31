//! Explicit conversion of UTC-adjusted Parquet timestamps. Absolute epoch
//! counts and uniform simulation ticks are different coordinates.
use super::{Batch, Cancellation, Error, Input, Reader, Role, Window, decode};
use millrace_symbols::time::{Coordinate, Grid};
use parquet::{
    basic::{LogicalType, TimeUnit, Type},
    schema::types::ColumnDescriptor,
};
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone)]
pub struct Clock {
    origin: Coordinate,
    grid: Grid,
    coverage: Range<i64>,
    base: i64,
    changes: Arc<[i64]>,
}

impl Clock {
    /// Coverage and effective positive leap dates are POSIX whole seconds.
    /// The base is the uniform-minus-POSIX offset at the lower bound.
    pub fn new(
        origin: Coordinate,
        grid: Grid,
        coverage: Range<i64>,
        base: i64,
        changes: Vec<i64>,
    ) -> Result<Self, Error> {
        if coverage.is_empty()
            || changes.windows(2).any(|p| p[0] >= p[1])
            || changes.iter().any(|&v| v <= coverage.start || v >= coverage.end)
        {
            return Err(Error::Schema);
        }

        Ok(Self {
            origin,
            grid,
            coverage,
            base,
            changes: changes.into(),
        })
    }

    fn instant(&self, raw: i64, units: i64) -> Option<u64> {
        let second = raw.div_euclid(units);

        if !self.coverage.contains(&second) {
            return None;
        }

        let changes = self.changes.partition_point(|&v| v <= second);
        let correction = self.base.checked_add(changes.try_into().ok()?)?;
        let whole = second.checked_add(correction)?;

        // A reciprocal-second grid and a whole-second origin cover the
        // ordinary timestamp columns. Stay in integer coordinates per row.
        let (origin, part) = self.origin.parts();

        let step = self.grid.step();

        if part.numerator() == 0 && step.numerator() == 1 {
            let rate = i128::from(step.denominator());
            let sub = i128::from(raw.rem_euclid(units)) * rate;
            let divisor = i128::from(units);

            if sub % divisor != 0 {
                return None;
            }

            let result = (i128::from(whole) - i128::from(origin)) * rate + sub / divisor;

            return (0..=i128::from(i64::MAX)).contains(&result).then_some(result as u64);
        }

        let fraction = millrace_rational::Rational::new(raw.rem_euclid(units), units).ok()?;

        Coordinate::seconds(whole).advance(fraction)?.tick(self.origin, self.grid)
    }

    pub fn reader(&self, window: Option<Window>) -> Timed {
        Timed { clock: self.clone(), window }
    }
}

pub struct Timed {
    clock: Clock,
    window: Option<Window>,
}

impl Reader for Timed {
    fn identity(&self) -> Vec<u8> {
        let mut result = b"parquet.uniform".to_vec();
        let clock = &self.clock;

        let (whole, part) = clock.origin.parts();

        let step = clock.grid.step();

        for n in [
            whole,
            part.numerator(),
            part.denominator(),
            step.numerator(),
            step.denominator(),
            clock.coverage.start,
            clock.coverage.end,
            clock.base,
            clock.changes.len() as i64,
        ]
        .into_iter()
        .chain(clock.changes.iter().copied())
        {
            result.extend(n.to_le_bytes());
        }

        if let Some(window) = &self.window {
            result.extend(window.identity())
        }

        result
    }

    fn decode(&self, input: Input, projection: &mut Batch<'_>, stop: &dyn Cancellation) -> Result<(), Error> {
        decode(input, projection, stop, self.window.as_ref(), Some(&self.clock))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Conversion<'a> {
    clock: &'a Clock,
    units: i64,
}

impl<'a> Conversion<'a> {
    pub(super) fn resolve(desc: &ColumnDescriptor, role: &Role, clock: Option<&'a Clock>) -> Option<Self> {
        if !matches!(role, Role::Event | Role::Available)
            || desc.physical_type() != Type::INT64
            || desc.path().parts().len() != 1
            || desc.max_rep_level() != 0
            || desc.max_def_level() > 1
        {
            return None;
        }

        let LogicalType::Timestamp { is_adjusted_to_u_t_c: true, unit } = desc.logical_type_ref()? else {
            return None;
        };

        let units = match unit {
            TimeUnit::MILLIS => 1000,
            TimeUnit::MICROS => 1_000_000,
            TimeUnit::NANOS => 1_000_000_000,
        };

        Some(Self { clock: clock?, units })
    }

    pub(super) fn convert(self, n: i64) -> Option<i64> {
        self.clock.instant(n, self.units)?.try_into().ok()
    }
}
