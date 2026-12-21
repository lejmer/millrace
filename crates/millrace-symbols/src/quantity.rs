use millrace_core::InstrumentId;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NumberDomain {
    Integer,
    Rational,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Currency {
    SEK,
    EUR,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unit {
    Scalar,
    Money(Currency),
    Price(Currency, InstrumentId),
    SharesPerLot(InstrumentId),
    CostPerLot(Currency, InstrumentId),
    Lots(InstrumentId),
    Shares(InstrumentId),
}

/// Numerical representation and economic dimension.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QuantityType {
    pub domain: NumberDomain,
    pub unit: Unit,
}

impl QuantityType {
    pub const fn integer(unit: Unit) -> Self {
        Self {
            domain: NumberDomain::Integer,
            unit,
        }
    }

    pub const fn rational(unit: Unit) -> Self {
        Self {
            domain: NumberDomain::Rational,
            unit,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValueType {
    Quantity(QuantityType),
    Boolean,
}

impl From<QuantityType> for ValueType {
    fn from(quantity: QuantityType) -> Self {
        Self::Quantity(quantity)
    }
}
