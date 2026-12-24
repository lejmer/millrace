use crate::{NumberDomain, Unit, ValueType};
use millrace_core::{AssumptionId, ColumnId};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct AssumptionRef {
    pub id: AssumptionId,
    pub revision: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputAccess {
    Readable,
    Restricted,
}

/// Exact input representation. The unit comes from the declaration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScalarValue {
    Boolean(bool),
    Integer(i64),
    Ratio { numerator: i64, denominator: i64 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BindingSource {
    Column(ColumnId),
    Fixed(ScalarValue),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InputBinding {
    pub ty: ValueType,
    pub source: BindingSource,
    pub access: InputAccess,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputDomainError {
    WrongType,
    NonPositiveDenominator,
    InvalidLotSize,
    NonPositivePrice,
}

impl InputBinding {
    pub fn column(column: ColumnId, ty: impl Into<ValueType>) -> Self {
        Self {
            ty: ty.into(),
            source: BindingSource::Column(column),
            access: InputAccess::Readable,
        }
    }

    /// Check declarations during compilation, including any fixed value.
    #[inline]
    pub fn validate(self) -> Result<(), InputDomainError> {
        if let ValueType::Quantity(q) = self.ty
            && matches!(q.unit, Unit::SharesPerLot(_))
            && q.domain != NumberDomain::Integer
        {
            return Err(InputDomainError::InvalidLotSize);
        }
        if let BindingSource::Fixed(value) = self.source {
            self.check_value(value)?;
        }
        Ok(())
    }

    /// Apply the same domain rules to a future instance value before execution.
    #[inline]
    pub fn check_value(self, value: ScalarValue) -> Result<(), InputDomainError> {
        let ValueType::Quantity(quantity) = self.ty else {
            return match value {
                ScalarValue::Boolean(_) => Ok(()),
                _ => Err(InputDomainError::WrongType),
            };
        };
        let numerator = match value {
            ScalarValue::Integer(n) => n,
            ScalarValue::Ratio {
                numerator,
                denominator,
            } if quantity.domain == NumberDomain::Rational => {
                if denominator <= 0 {
                    return Err(InputDomainError::NonPositiveDenominator);
                }
                numerator
            }
            _ => return Err(InputDomainError::WrongType),
        };
        match quantity.unit {
            Unit::SharesPerLot(_) if numerator <= 0 || quantity.domain != NumberDomain::Integer => {
                Err(InputDomainError::InvalidLotSize)
            }
            Unit::Price(_, _) if numerator <= 0 => Err(InputDomainError::NonPositivePrice),
            _ => Ok(()),
        }
    }
}
