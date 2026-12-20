use crate::InstrumentId;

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
    Money(Currency),
    Shares(InstrumentId),
}

/// Subtraction preserves the domain and unit. Conversions must be explicit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct QuantityType {
    pub domain: NumberDomain,
    pub unit: Unit,
}
