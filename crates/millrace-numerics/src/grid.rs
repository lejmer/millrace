//! Explicit projection onto an affine lattice. Keep ordinary exact inputs
//! in bounded arithmetic. Fall back only if an intermediate would overflow
//! or a binary value needs a wider fraction.
use crate::{ArithmeticError::Overflow, Fault, Number, Rational};
use num_rational::BigRational;
use num_traits::{One, ToPrimitive, Zero};

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rounding {
    Down,
    Up,
    NearestEven,
}

impl Rounding {
    pub fn project(self, value: Number, step: Number, anchor: Option<Number>) -> Result<Number, Fault> {
        let anchor = anchor.unwrap_or_else(|| Number::small(step.domain(), 0));

        if step.domain() != anchor.domain() {
            return Err(Fault::Domain);
        }

        if let (Number::Int(x), Number::Int(s), Number::Int(a)) = (value, step, anchor) {
            if s <= 0 {
                return Err(Fault::Domain);
            }

            let delta = i128::from(x) - i128::from(a);
            let width = i128::from(s);
            let offset = self.index(delta, width) * width;

            return Ok(Number::Int((i128::from(a) + offset).try_into().map_err(|_| Overflow)?));
        }

        if let (Some(x), Some(s), Some(a)) = (fraction(value), fraction(step), fraction(anchor)) {
            if s.numerator() <= 0 {
                return Err(Fault::Domain);
            }

            if let Some(y) = self.bounded(x, s, a) {
                return match step {
                    Number::Int(_) => Ok(Number::Int(y.as_integer().ok_or(Overflow)?)),
                    Number::Real(_) => {
                        // A sum of binary fractions has a power-of-two denominator.
                        Ok(Number::Real(y.numerator() as f64 / y.denominator() as f64))
                    }
                    _ => Ok(Number::Ratio(y)),
                };
            }
        }

        self.wide(value, step, anchor)
    }

    fn index(self, n: i128, d: i128) -> i128 {
        let q = n.div_euclid(d);
        let r = n.rem_euclid(d);

        let up = match self {
            Self::Down => false,
            Self::Up => r != 0,
            Self::NearestEven => r > d - r || (r == d - r && q & 1 != 0),
        };

        q + i128::from(up)
    }

    fn bounded(self, x: Rational, s: Rational, a: Rational) -> Option<Rational> {
        let delta = x.checked_sub(a).ok()?;
        let n = i128::from(delta.numerator()) * i128::from(s.denominator());
        let d = i128::from(delta.denominator()) * i128::from(s.numerator());
        let k = i64::try_from(self.index(n, d)).ok()?;

        a.checked_add(s.checked_mul(k.into()).ok()?).ok()
    }

    fn wide(self, value: Number, step: Number, anchor: Number) -> Result<Number, Fault> {
        let x = exact(value)?;
        let s = exact(step)?;
        let a = exact(anchor)?;

        if s <= BigRational::zero() {
            return Err(Fault::Domain);
        }

        let steps = (x - &a) / &s;
        let mut k = steps.floor();

        let up = match self {
            Self::Down => false,
            Self::Up => !steps.is_integer(),
            Self::NearestEven => {
                let r = steps - &k;
                let twice = &r + &r;

                twice > BigRational::one() || (twice.is_one() && !(k.numer() % 2_i32).is_zero())
            }
        };

        if up {
            k += BigRational::one();
        }

        let y = a + k * s;

        Ok(match step {
            Number::Int(_) => Number::Int(y.to_i64().ok_or(Overflow)?),
            Number::Ratio(_) => Number::Ratio(Rational::new(
                y.numer().to_i64().ok_or(Overflow)?,
                y.denom().to_i64().ok_or(Overflow)?,
            )?),
            Number::Real(_) => Number::Real(y.to_f64().filter(|v| v.is_finite()).ok_or(Overflow)?),
            _ => return Err(Fault::Domain),
        })
    }
}

fn fraction(x: Number) -> Option<Rational> {
    match x {
        Number::Int(i) => Some(i.into()),
        Number::Ratio(q) => Some(q),
        Number::Real(0.0) => Some(0.into()),
        Number::Real(x) if x.is_normal() => {
            let bits = x.to_bits();
            let mantissa = (1_u64 << 52) | (bits & ((1_u64 << 52) - 1));
            let shift = mantissa.trailing_zeros();
            let magnitude = (mantissa >> shift) as i64;

            let n = if x < 0.0 {
                -magnitude
            } else {
                magnitude
            };

            let exponent = ((bits >> 52) & 2047) as i32 - 1075 + shift as i32;

            match exponent {
                -62..=-1 => Rational::new(n, 1_i64 << -exponent).ok(),
                0..=62 => Some(n.checked_mul(1_i64 << exponent)?.into()),
                _ => None,
            }
        }
        _ => None,
    }
}

fn exact(x: Number) -> Result<BigRational, Fault> {
    if let Number::Real(f) = x {
        return BigRational::from_float(f).ok_or(Fault::Domain);
    }

    let q = fraction(x).ok_or(Fault::Domain)?;

    Ok(BigRational::new(q.numerator().into(), q.denominator().into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Number::{Int, Ratio, Real};
    use Rounding::{Down, NearestEven, Up};

    #[test]
    fn exact_ties_and_both_limits() {
        for (x, y) in [
            (-7, -8),
            (-5, -4),
            (-3, -4),
            (-1, 0),
            (1, 0),
            (3, 4),
            (5, 4),
            (7, 8),
        ] {
            assert_eq!(NearestEven.project(Int(x), Int(2), None), Ok(Int(y)));
        }

        assert_eq!(Up.project(Int(i64::MAX), Int(2), None), Err(Overflow.into()));
        assert_eq!(Down.project(Int(i64::MIN), Int(2), Some(Int(i64::MAX))), Err(Overflow.into()));

        let x = Ratio(i64::MAX.into());
        let s = Ratio(Rational::new(1, i64::MAX).unwrap());

        assert_eq!(Up.project(x, s, Some(Ratio(i64::MIN.into()))), Ok(x));
        assert_eq!(Down.project(Int(0), Int(0), None), Err(Fault::Domain));
        assert_eq!(Up.project(Real(f64::NAN), Int(1), None), Err(Fault::Domain));
        assert_eq!(Up.project(Int(1), Real(f64::INFINITY), None), Err(Fault::Domain));
    }

    #[test]
    fn preserve_exact_binary_input_including_subnormals() {
        // Binary 0.1 lies above one tenth. Rounding the quotient as
        // binary64 before taking the ceiling would lose that distinction.
        let tenth = Ratio(Rational::new(1, 10).unwrap());

        assert_eq!(Up.project(Real(0.1), tenth, None), Ok(Ratio(Rational::new(1, 5).unwrap())));
        assert_eq!(Down.project(Real(0.1), tenth, None), Ok(tenth));
        assert_eq!(Up.project(Real(f64::from_bits(1)), Int(1), None), Ok(Int(1)));
        assert_eq!(Up.project(Real(-0.0), Int(1), None), Ok(Int(0)));
        assert_eq!(NearestEven.project(Real(0.625), Real(0.25), None), Ok(Real(0.5)));
    }

    #[test]
    fn fast_path_agrees_with_wide_projection() {
        for i in -30..=30 {
            for mode in [Down, Up, NearestEven] {
                for (x, s, a) in [
                    (Int(i), Int(4), Int(-11)),
                    (
                        Ratio(Rational::new(i, 5).unwrap()),
                        Ratio(Rational::new(2, 7).unwrap()),
                        Ratio(Rational::HALF),
                    ),
                    (Real(i as f64 / 8.0), Real(0.125), Real(0.0625)),
                    (
                        Real(i as f64 / 17.0),
                        Ratio(Rational::new(1, 1000).unwrap()),
                        Ratio(Rational::HALF),
                    ),
                ] {
                    assert_eq!(mode.project(x, s, Some(a)), mode.wide(x, s, a));
                }
            }
        }
    }
}
