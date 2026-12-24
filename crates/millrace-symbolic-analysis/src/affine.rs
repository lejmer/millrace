use std::cmp::Ordering;

use millrace_numerics::{ArithmeticError, Rational};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Relation {
    AtLeast,
    AtMost,
    Less,
    Greater,
}

impl Relation {
    pub fn holds(self, left: Rational, right: Rational) -> bool {
        match self {
            Self::AtLeast => left >= right,
            Self::AtMost => left <= right,
            Self::Less => left < right,
            Self::Greater => left > right,
        }
    }

    pub(crate) fn reverse(self) -> Self {
        match self {
            Self::AtLeast => Self::AtMost,
            Self::AtMost => Self::AtLeast,
            Self::Less => Self::Greater,
            Self::Greater => Self::Less,
        }
    }

    // floor(x) is integral even when the requested bound is fractional.
    pub(crate) fn through_floor(self, h: Rational) -> Result<(Self, Rational), ArithmeticError> {
        let n = h.floor();
        let bump = match self {
            Self::AtLeast | Self::Less => h.denominator() != 1,
            Self::AtMost | Self::Greater => true,
        };
        let boundary = n
            .checked_add(i64::from(bump))
            .ok_or(ArithmeticError::Overflow)?;
        let relation = match self {
            Self::AtLeast | Self::Greater => Self::AtLeast,
            Self::AtMost | Self::Less => Self::Less,
        };
        Ok((relation, boundary.into()))
    }
}

/// Offset + coefficient times the query parameter, in the compared operand's unit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AffineBound {
    pub offset: Rational,
    pub coefficient: Rational,
}

impl AffineBound {
    pub fn at(self, parameter: Rational) -> Result<Rational, ArithmeticError> {
        self.offset
            .checked_add(self.coefficient.checked_mul(parameter)?)
    }

    pub(crate) fn constant(value: impl Into<Rational>) -> Self {
        Self {
            offset: value.into(),
            coefficient: 0.into(),
        }
    }

    pub(crate) fn scalar(self) -> Option<Rational> {
        (self.coefficient.numerator() == 0).then_some(self.offset)
    }

    pub(crate) fn sign(self, positive_parameter: bool) -> Option<Ordering> {
        let offset = self.offset.numerator().cmp(&0);
        let slope = self.coefficient.numerator().cmp(&0);
        if slope == Ordering::Equal {
            return Some(offset);
        }
        if positive_parameter && (offset == Ordering::Equal || offset == slope) {
            return Some(slope);
        }
        None
    }

    pub(crate) fn compare(self, relation: Relation, rhs: Self, positive: bool) -> Option<bool> {
        if let (Some(a), Some(b)) = (self.scalar(), rhs.scalar()) {
            return Some(relation.holds(a, b));
        }
        let sign = self.sub(rhs).ok()?.sign(positive)?;
        Some(match relation {
            Relation::AtLeast => sign.is_ge(),
            Relation::AtMost => sign.is_le(),
            Relation::Greater => sign.is_gt(),
            Relation::Less => sign.is_lt(),
        })
    }

    pub(crate) fn add(self, rhs: Self) -> Result<Self, ArithmeticError> {
        Ok(Self {
            offset: self.offset.checked_add(rhs.offset)?,
            coefficient: self.coefficient.checked_add(rhs.coefficient)?,
        })
    }

    pub(crate) fn sub(self, rhs: Self) -> Result<Self, ArithmeticError> {
        Ok(Self {
            offset: self.offset.checked_sub(rhs.offset)?,
            coefficient: self.coefficient.checked_sub(rhs.coefficient)?,
        })
    }

    pub(crate) fn product(self, rhs: Self) -> Option<Result<Self, ArithmeticError>> {
        let (factor, term) = match self.scalar() {
            Some(n) => (n, rhs),
            None => (rhs.scalar()?, self),
        };
        Some(term.scale(factor))
    }

    fn scale(self, factor: Rational) -> Result<Self, ArithmeticError> {
        Ok(Self {
            offset: self.offset.checked_mul(factor)?,
            coefficient: self.coefficient.checked_mul(factor)?,
        })
    }

    pub(crate) fn divide(self, n: Rational) -> Result<Self, ArithmeticError> {
        Ok(Self {
            offset: self.offset.checked_div(n)?,
            coefficient: self.coefficient.checked_div(n)?,
        })
    }
}
