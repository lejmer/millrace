use super::Grid;
use millrace_rational::Rational;

/// Exact absolute seconds on a uniform timeline. Keep the fractional
/// part nonnegative, so lexicographic comparison is chronological.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct Coordinate {
    whole: i64,
    fraction: Rational,
}

impl Coordinate {
    pub fn seconds(whole: i64) -> Self {
        Self { whole, fraction: 0.into() }
    }

    pub fn from_units(n: i64, units_per_second: i64) -> Option<Self> {
        if units_per_second <= 0 {
            return None;
        }

        Some(Self {
            whole: n.div_euclid(units_per_second),
            fraction: Rational::new(n.rem_euclid(units_per_second), units_per_second).ok()?,
        })
    }

    pub fn parts(self) -> (i64, Rational) {
        (self.whole, self.fraction)
    }

    pub fn advance(self, offset: Rational) -> Option<Self> {
        let delta = Self::from_units(offset.numerator(), offset.denominator())?;
        let whole = i128::from(self.whole) + i128::from(delta.whole);

        // Add fractions by comparison to the complement. Neither reduced
        // numerator can overflow while the denominator is representable.
        let complement = Rational::ONE.checked_sub(delta.fraction).ok()?;
        let carry = self.fraction >= complement;

        let fraction = if carry {
            self.fraction.checked_sub(complement)
        } else {
            self.fraction.checked_add(delta.fraction)
        }
        .ok()?;

        Some(Self {
            whole: (whole + i128::from(carry)).try_into().ok()?,
            fraction,
        })
    }

    pub fn since(self, origin: Self) -> Option<Rational> {
        let delta = i128::from(self.whole) - i128::from(origin.whole);
        let fraction = self.fraction.checked_sub(origin.fraction).ok()?;
        let denominator = fraction.denominator();
        let numerator = delta * i128::from(denominator) + i128::from(fraction.numerator());

        Rational::new(numerator.try_into().ok()?, denominator).ok()
    }

    pub fn tick(self, origin: Self, grid: Grid) -> Option<u64> {
        grid.ticks(self.since(origin)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_even_when_absolute_nanoseconds_do_not_fit() {
        let ns = Rational::new(1, 1_000_000_000).unwrap();
        let negative = Coordinate::from_units(-1, 4).unwrap();

        assert_eq!(negative.parts(), (-1, Rational::new(3, 4).unwrap()));
        assert_eq!(negative.advance(Rational::new(1, 4).unwrap()), Some(Coordinate::seconds(0)));

        let epoch = Coordinate::seconds(i64::MAX - 1);
        let later = epoch.advance(ns).unwrap();

        assert!(later > epoch);
        assert_eq!(later.since(epoch), Some(ns));
        assert_eq!(later.tick(epoch, Grid::new(ns).unwrap()), Some(1));
        assert_eq!(later.tick(epoch, Grid::new(1.into()).unwrap()), None);
        assert_eq!(later.since(Coordinate::seconds(0)), None);
        assert_eq!(later.advance(2.into()), None);
        assert_eq!(Coordinate::seconds(i64::MIN).since(Coordinate::seconds(i64::MAX)), None);
    }
}
