//! Exact decimal input shared by source literals and external bindings.
use crate::Rational;
use num_bigint::BigInt;
use num_rational::BigRational;
use num_traits::ToPrimitive;

impl Rational {
    /// Parse a signed decimal in units scaled by 10^scale. Validate separators
    /// here too, since an external binding has not passed through the lexer.
    pub fn from_decimal(text: &str, scale: i64) -> Option<Self> {
        let negative = text.starts_with('-');
        let mut fractional = false;
        let mut digit = false;
        let mut places = 0;
        let mut zeros = 0;

        // Removing decimal trailing zeros leaves a factor of 2 or 5 in
        // every remaining denominator place. At most 62 places and 19
        // integer digits can survive reduction to signed 64-bit components.
        let mut digits = [b'0'; 81];
        let mut len = 0usize;

        for b in text.bytes().skip(usize::from(negative)) {
            match b {
                b'0'..=b'9' => {
                    digit = true;
                    places += i64::from(fractional);

                    if b == b'0' {
                        if len != 0 {
                            zeros += 1;
                        }
                    } else {
                        len += zeros;
                        *digits.get_mut(len)? = b;
                        len += 1;
                        zeros = 0;
                    }
                }
                b'_' if digit => digit = false,
                b'.' if digit && !fractional => {
                    fractional = true;
                    digit = false;
                }
                _ => return None,
            }
        }

        if !digit {
            return None;
        }

        if len == 0 {
            return Some(0.into());
        }

        let power = scale.checked_add(zeros as i64 - places)?;

        if !(-62..=18).contains(&power) {
            return None;
        }

        let significant = &digits[..len];

        // Ordinary literals need no heap storage.
        if (len <= 18 || len == 19 && power >= 0) && power >= -18 {
            let mut n = 0i64;

            for &d in significant {
                n = n.checked_mul(10)?.checked_sub(i64::from(d - b'0'))?;
            }

            let n = if negative {
                n
            } else {
                n.checked_neg()?
            };

            let k = 10i64.pow(power.unsigned_abs() as u32);

            if power >= 0 {
                return Some(n.checked_mul(k)?.into());
            }

            return Self::new(n, k).ok();
        }

        let n = BigInt::parse_bytes(significant, 10)?;

        let q = BigRational::new(
            if negative {
                -n
            } else {
                n
            },
            BigInt::from(10).pow(u32::try_from(-power).ok()?),
        );

        Self::new(q.numer().to_i64()?, q.denom().to_i64()?).ok()
    }
}

#[cfg(test)]
mod tests {
    use crate::Rational as Q;

    #[test]
    fn exact_decimals_reduce_before_checking_storage() {
        assert_eq!(Q::from_decimal("-9_223_372_036_854_775_808", 0), Some(i64::MIN.into()));
        assert_eq!(Q::from_decimal("25.30", 2), Some(2530.into()));

        assert_eq!(
            Q::from_decimal("0.0000000000000000005", 0),
            Q::new(1, 2_000_000_000_000_000_000).ok()
        );

        assert_eq!(Q::from_decimal("922337203685477580.8", 0), Q::new(4611686018427387904, 5).ok());
        assert_eq!(Q::from_decimal("100000000000000000000000000000", -29), Some(1.into()));

        for bad in [
            "",
            "-",
            "1.",
            "1__2",
            "_1",
            "1_.0",
            "1._0",
            "1.0_",
            "1.0.0",
            "--1",
            "9223372036854775808",
        ] {
            assert_eq!(Q::from_decimal(bad, 0), None, "{bad}");
        }
    }
}
