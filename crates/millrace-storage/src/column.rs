use std::ops::Range;

use millrace_backend::{Column, Destination};
use millrace_numerics::Rational;
use millrace_symbols::{NumberDomain, ValueType};

/// Homogeneous values. The plan supplies the unit and the domain checks.
#[derive(Clone, Debug)]
pub enum ColumnData {
    Boolean(Box<[bool]>),
    Integer(Box<[i64]>),
    Rational(Box<[Rational]>),
}

impl ColumnData {
    pub fn len(&self) -> usize {
        match self {
            Self::Boolean(v) => v.len(),
            Self::Integer(v) => v.len(),
            Self::Rational(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn values(&self) -> Column<'_> {
        self.prefix(self.len())
    }

    pub(super) fn prefix(&self, count: usize) -> Column<'_> {
        match self {
            Self::Boolean(v) => Column::Boolean(&v[..count]),
            Self::Integer(v) => Column::Integer(&v[..count]),
            Self::Rational(v) => Column::Rational(&v[..count]),
        }
    }

    pub(super) fn destination(&mut self, range: Range<usize>) -> Destination<'_> {
        match self {
            Self::Boolean(v) => Destination::Boolean(&mut v[range]),
            Self::Integer(v) => Destination::Integer(&mut v[range]),
            Self::Rational(v) => Destination::Rational(&mut v[range]),
        }
    }

    pub(super) fn compatible(&self, ty: ValueType) -> bool {
        match (self, ty) {
            (Self::Boolean(_), ValueType::Boolean) => true,
            (Self::Integer(_), ValueType::Quantity(_)) => true,
            (Self::Rational(_), ValueType::Quantity(q)) => q.domain == NumberDomain::Rational,
            _ => false,
        }
    }

    pub(super) fn zeroed(ty: ValueType, count: usize) -> Option<Self> {
        match ty {
            ValueType::Boolean => Some(Self::Boolean(filled(count, false)?)),
            ValueType::Quantity(q) => match q.domain {
                NumberDomain::Integer => Some(Self::Integer(filled(count, 0)?)),
                NumberDomain::Rational => Some(Self::Rational(filled(count, 0.into())?)),
            },
        }
    }
}

pub(super) fn filled<T: Copy>(count: usize, value: T) -> Option<Box<[T]>> {
    let mut values = Vec::new();

    values.try_reserve_exact(count).ok()?;
    values.resize(count, value);

    Some(values.into_boxed_slice())
}
