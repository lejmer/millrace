//! Exact grid selection and checked conversion at the scheduling boundary.
//! The queue continues to compare integer ticks and batches.

mod coordinate;

pub use coordinate::Coordinate;
pub use millrace_rational::Rational;

/// An epoch-relative clock with an integral number of ticks per second.
/// Every admitted tick can be recovered exactly as a language Instant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Frequency(std::num::NonZeroU64);

impl Frequency {
    pub const SECOND: Self = Self(std::num::NonZeroU64::MIN);

    pub fn from_step(step: Rational) -> Option<Self> {
        if step.numerator() != 1 {
            return None;
        }

        Some(Self(std::num::NonZeroU64::new(step.denominator().try_into().ok()?)?))
    }

    pub fn hz(self) -> u64 {
        self.0.get()
    }

    pub fn grid(self) -> Grid {
        Grid(Rational::new(1, self.hz() as i64).unwrap())
    }

    pub fn elapsed(self, tick: u64) -> Option<Rational> {
        Rational::new(i64::try_from(tick).ok()?, self.hz() as i64).ok()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Grid(Rational);

impl Grid {
    pub fn new(step: Rational) -> Option<Self> {
        (step.numerator() > 0).then_some(Self(step))
    }

    pub fn step(self) -> Rational {
        self.0
    }

    /// The coarsest grid for declared offsets. Zero carries no alignment
    /// information. Callers must never supply selected future observations.
    pub fn infer(offsets: impl IntoIterator<Item = Rational>) -> Option<Self> {
        let mut numerator = 0;
        let mut denominator = 1_i64;

        for offset in offsets {
            if offset.numerator() == 0 {
                continue;
            }

            numerator = gcd(numerator, offset.numerator().unsigned_abs());

            // For reduced fractions, gcd(n_i) and lcm(d_i) are coprime.
            let common = gcd(denominator as u64, offset.denominator() as u64) as i64;

            denominator = (denominator / common).checked_mul(offset.denominator())?;
        }

        if numerator == 0 {
            return Some(Self(1.into()));
        }

        Self::new(Rational::new(numerator.try_into().ok()?, denominator).ok()?)
    }

    /// Convert an offset from the run origin without rounding.
    pub fn ticks(self, elapsed: Rational) -> Option<u64> {
        let count = elapsed.checked_div(self.0).ok()?.as_integer()?;

        u64::try_from(count).ok()
    }
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }

    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_subnanosecond_frequency() {
        let step = Rational::new(1, 10_000_000_000).unwrap();
        let hz = Frequency::from_step(step).unwrap();

        assert_eq!(hz.hz(), 10_000_000_000);
        assert_eq!(hz.elapsed(1), Some(step));
        assert_eq!(hz.grid().ticks(step), Some(1));
    }

    #[test]
    fn exact_subdivisions_and_horizon() {
        let frame = Rational::new(1, 60).unwrap();
        let ns = Rational::new(1, 1_000_000_000).unwrap();
        let grid = Grid::infer([ns, 0.into(), frame]).unwrap();

        assert_eq!(grid.step(), Rational::new(1, 3_000_000_000).unwrap());
        assert_eq!(grid.ticks(ns), Some(3));
        assert_eq!(grid.ticks(frame), Some(50_000_000));
        assert_eq!(grid.ticks(31_536_000.into()), Some(94_608_000_000_000_000));
        assert_eq!(Grid::new(ns).unwrap().ticks(frame), None);
        assert_eq!(grid.ticks((-1).into()), None);
    }

    #[test]
    fn checked_limits_and_unconstrained_grid() {
        let grid = Grid::infer([]).unwrap();

        assert_eq!(grid.step(), 1.into());
        assert_eq!(grid.ticks((1_i64 << 62).into()), Some(1 << 62));
        assert_eq!(grid.ticks(i64::MAX.into()), Some(i64::MAX as u64));
        assert_eq!(Grid::new(0.into()), None);

        assert_eq!(
            Grid::infer([
                Rational::new(1, i64::MAX).unwrap(),
                Rational::new(1, 2).unwrap()
            ]),
            None
        );
    }
}
