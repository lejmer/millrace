use crate::{NumberDomain, Unit, ValueType};
use millrace_core::{AssumptionId, ColumnId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AssumptionRef {
    pub id: AssumptionId,
    pub revision: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Access {
    Readable,
    Restricted,
}

/// Exact input representation. The unit comes from the declaration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scalar {
    Boolean(bool),
    Integer(i64),
    Ratio { numerator: i64, denominator: i64 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    Column(ColumnId),
    Fixed(Scalar),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Binding {
    pub ty: ValueType,
    pub source: Source,
    pub access: Access,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DomainError {
    WrongType,
    NonPositiveDenominator,
    InvalidLotSize,
    NonPositivePrice,
}

impl Binding {
    pub fn column(column: ColumnId, ty: impl Into<ValueType>) -> Self {
        Self {
            ty: ty.into(),
            source: Source::Column(column),
            access: Access::Readable,
        }
    }

    /// Check declarations during compilation, including any fixed value.
    #[inline]
    pub fn validate(self) -> Result<(), DomainError> {
        if let ValueType::Quantity(q) = self.ty
            && matches!(q.unit, Unit::SharesPerLot(_))
            && q.domain != NumberDomain::Integer
        {
            return Err(DomainError::InvalidLotSize);
        }
        if let Source::Fixed(value) = self.source {
            self.check_value(value)?;
        }
        Ok(())
    }

    /// Apply the same domain rules to a future instance value before execution.
    pub fn check_value(self, value: Scalar) -> Result<(), DomainError> {
        let ValueType::Quantity(quantity) = self.ty else {
            return match value {
                Scalar::Boolean(_) => Ok(()),
                _ => Err(DomainError::WrongType),
            };
        };
        let numerator = match value {
            Scalar::Integer(n) => n,
            Scalar::Ratio {
                numerator,
                denominator,
            } if quantity.domain == NumberDomain::Rational => {
                if denominator <= 0 {
                    return Err(DomainError::NonPositiveDenominator);
                }
                numerator
            }
            _ => return Err(DomainError::WrongType),
        };
        match quantity.unit {
            Unit::SharesPerLot(_) if numerator <= 0 || quantity.domain != NumberDomain::Integer => {
                Err(DomainError::InvalidLotSize)
            }
            Unit::Price(_, _) if numerator <= 0 => Err(DomainError::NonPositivePrice),
            _ => Ok(()),
        }
    }
}
