use millrace::{BinaryOperator, NumberDomain, ScalarValue, ValueType};
use millrace_backend::{Column, Destination};
use millrace_numerics::{ArithmeticError, Rational};

/// Tagged values are private to the scalar test implementation.
#[derive(Clone, Copy, Debug)]
pub(super) enum Value {
    Boolean(bool),
    Integer(i64),
    Rational(Rational),
}

impl Value {
    pub fn from_fixed(value: ScalarValue, ty: ValueType) -> Self {
        match value {
            ScalarValue::Boolean(v) => Self::Boolean(v),
            ScalarValue::Integer(v) => Self::number(v, ty),
            ScalarValue::Ratio {
                numerator,
                denominator,
            } => Self::Rational(Rational::new(numerator, denominator).expect("validated binding")),
        }
    }

    pub fn number(n: i64, ty: ValueType) -> Self {
        match ty {
            ValueType::Quantity(q) if q.domain == NumberDomain::Integer => Self::Integer(n),
            ValueType::Quantity(_) => Self::Rational(n.into()),
            ValueType::Boolean => unreachable!("checked numeric signature"),
        }
    }

    pub fn read(column: Column<'_>, row: usize, ty: ValueType) -> Self {
        match column {
            Column::Boolean(v) => Self::Boolean(v[row]),
            Column::Integer(v) => Self::number(v[row], ty),
            Column::Rational(v) => Self::Rational(v[row]),
        }
    }

    pub fn scalar(self) -> ScalarValue {
        match self {
            Self::Boolean(v) => ScalarValue::Boolean(v),
            Self::Integer(v) => ScalarValue::Integer(v),
            Self::Rational(v) => ScalarValue::Ratio {
                numerator: v.numerator(),
                denominator: v.denominator(),
            },
        }
    }

    pub fn write(self, destination: &mut Destination<'_>, lane: usize) {
        match (self, destination) {
            (Self::Integer(v), Destination::Integer(out)) => out[lane] = v,
            (Self::Boolean(v), Destination::Boolean(out)) => out[lane] = v,
            (Self::Rational(v), Destination::Rational(out)) => out[lane] = v,
            _ => unreachable!("checked output layout"),
        }
    }

    pub fn rational(self) -> Rational {
        match self {
            Self::Integer(v) => v.into(),
            Self::Rational(v) => v,
            Self::Boolean(_) => unreachable!("checked numeric signature"),
        }
    }

    pub fn binary(self, op: BinaryOperator, other: Self) -> Result<Self, ArithmeticError> {
        use BinaryOperator::{Add, Divide, Greater, Max, Multiply, Subtract};
        if let (Self::Integer(a), Self::Integer(b)) = (self, other) {
            let value = match op {
                Add => a.checked_add(b),
                Subtract => a.checked_sub(b),
                Multiply => a.checked_mul(b),
                Max => Some(a.max(b)),
                Greater => return Ok(Self::Boolean(a > b)),
                Divide => return Rational::from(a).checked_div(b.into()).map(Self::Rational),
            };
            return value.map(Self::Integer).ok_or(ArithmeticError::Overflow);
        }
        let (a, b) = (self.rational(), other.rational());
        let value = match op {
            Add => a.checked_add(b)?,
            Subtract => a.checked_sub(b)?,
            Multiply => a.checked_mul(b)?,
            Divide => a.checked_div(b)?,
            Max => a.max(b),
            Greater => return Ok(Self::Boolean(a > b)),
        };
        Ok(Self::Rational(value))
    }
}
