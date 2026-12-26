use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ArithmeticError {
    DivisionByZero,
    NonPositiveDenominator,
    Overflow,
}

/// Coprime components with a strictly positive denominator. Zero is 0/1.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[serde(into = "(i64, i64)", try_from = "(i64, i64)")]
pub struct Rational {
    numerator: i64,
    denominator: i64,
}

impl From<Rational> for (i64, i64) {
    fn from(value: Rational) -> Self {
        (value.numerator, value.denominator)
    }
}

impl TryFrom<(i64, i64)> for Rational {
    type Error = &'static str;

    fn try_from((numerator, denominator): (i64, i64)) -> Result<Self, Self::Error> {
        Self::new(numerator, denominator).map_err(|_| "invalid rational denominator")
    }
}

impl From<i64> for Rational {
    fn from(numerator: i64) -> Self {
        Self { numerator, denominator: 1 }
    }
}

impl Rational {
    pub const ONE: Self = Self { numerator: 1, denominator: 1 };
    pub const HALF: Self = Self { numerator: 1, denominator: 2 };

    pub fn as_integer(self) -> Option<i64> {
        (self.denominator == 1).then_some(self.numerator)
    }

    pub fn new(numerator: i64, denominator: i64) -> Result<Self, ArithmeticError> {
        if denominator <= 0 {
            return Err(ArithmeticError::NonPositiveDenominator);
        }

        let divisor = gcd(numerator, denominator);

        Ok(Self {
            numerator: numerator / divisor,
            denominator: denominator / divisor,
        })
    }

    pub fn numerator(self) -> i64 {
        self.numerator
    }

    pub fn denominator(self) -> i64 {
        self.denominator
    }

    pub fn floor(self) -> i64 {
        self.numerator.div_euclid(self.denominator)
    }

    pub fn checked_add(self, rhs: Self) -> Result<Self, ArithmeticError> {
        self.sum(rhs, 1)
    }

    pub fn checked_sub(self, rhs: Self) -> Result<Self, ArithmeticError> {
        self.sum(rhs, -1)
    }

    fn sum(self, rhs: Self, sign: i128) -> Result<Self, ArithmeticError> {
        if self.denominator == 1 && rhs.denominator == 1 {
            let value = if sign == 1 {
                self.numerator.checked_add(rhs.numerator)
            } else {
                self.numerator.checked_sub(rhs.numerator)
            };

            return value.map(Self::from).ok_or(ArithmeticError::Overflow);
        }

        let common = gcd(self.denominator, rhs.denominator);
        let a = i128::from(self.denominator / common);
        let b = i128::from(rhs.denominator / common);

        // Each product has magnitude < 2^126. The only possible common
        // factors left in the sum divide the original denominator GCD.
        let n = i128::from(self.numerator) * b + sign * i128::from(rhs.numerator) * a;
        let reduce = i128::from(gcd((n % i128::from(common)) as i64, common));

        Self::narrow(n / reduce, a * (i128::from(rhs.denominator) / reduce))
    }

    pub fn checked_mul(self, rhs: Self) -> Result<Self, ArithmeticError> {
        if self.denominator == 1 && rhs.denominator == 1 {
            return self
                .numerator
                .checked_mul(rhs.numerator)
                .map(Self::from)
                .ok_or(ArithmeticError::Overflow);
        }

        let a = gcd(self.numerator, rhs.denominator);
        let b = gcd(rhs.numerator, self.denominator);

        Self::narrow(
            i128::from(self.numerator / a) * i128::from(rhs.numerator / b),
            i128::from(self.denominator / b) * i128::from(rhs.denominator / a),
        )
    }

    pub fn checked_div(self, rhs: Self) -> Result<Self, ArithmeticError> {
        if rhs.numerator == 0 {
            return Err(ArithmeticError::DivisionByZero);
        }

        // Both numerators may be i64::MIN. Their GCD need not fit i64.
        let a = i128::from(unsigned_gcd(self.numerator.unsigned_abs(), rhs.numerator.unsigned_abs()));
        let b = gcd(self.denominator, rhs.denominator);
        let n = (i128::from(self.numerator) / a) * i128::from(rhs.denominator / b);
        let d = (i128::from(rhs.numerator) / a) * i128::from(self.denominator / b);

        Self::narrow(n * d.signum(), d.abs())
    }

    fn narrow(n: i128, d: i128) -> Result<Self, ArithmeticError> {
        Ok(Self {
            numerator: n.try_into().map_err(|_| ArithmeticError::Overflow)?,
            denominator: d.try_into().map_err(|_| ArithmeticError::Overflow)?,
        })
    }
}

impl Ord for Rational {
    fn cmp(&self, rhs: &Self) -> Ordering {
        let left = i128::from(self.numerator) * i128::from(rhs.denominator);
        let right = i128::from(rhs.numerator) * i128::from(self.denominator);

        left.cmp(&right)
    }
}

impl PartialOrd for Rational {
    fn partial_cmp(&self, rhs: &Self) -> Option<Ordering> {
        Some(self.cmp(rhs))
    }
}

fn gcd(n: i64, positive: i64) -> i64 {
    // The result is bounded by the positive argument.
    unsigned_gcd(n.unsigned_abs(), positive as u64) as i64
}

fn unsigned_gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }

    a
}
