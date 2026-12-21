use millrace_core::{NumberDomain, QuantityType, Unit, ValueType};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Max,
    Greater,
}

impl BinaryOp {
    /// Resolve a signature without evaluating either operand. Division
    /// produces an exact ratio and retains a guarded nonzero obligation.
    pub fn result_type(self, left: ValueType, right: ValueType) -> Option<ValueType> {
        let (ValueType::Quantity(a), ValueType::Quantity(b)) = (left, right) else {
            return None;
        };
        match self {
            Self::Add | Self::Subtract | Self::Max => (a == b).then_some(left),
            Self::Greater => (a == b).then_some(ValueType::Boolean),
            Self::Multiply => {
                let unit = product(a.unit, b.unit).or_else(|| product(b.unit, a.unit))?;
                let domain =
                    if a.domain == NumberDomain::Integer && b.domain == NumberDomain::Integer {
                        NumberDomain::Integer
                    } else {
                        NumberDomain::Rational
                    };
                Some(QuantityType { domain, unit }.into())
            }
            Self::Divide => Some(QuantityType::rational(quotient(a.unit, b.unit)?).into()),
        }
    }
}

fn product(a: Unit, b: Unit) -> Option<Unit> {
    match (a, b) {
        (Unit::Scalar, unit) => Some(unit),
        (Unit::Price(currency, i), Unit::Shares(j)) if i == j => Some(Unit::Money(currency)),
        (Unit::Price(currency, i), Unit::SharesPerLot(j)) if i == j => {
            Some(Unit::CostPerLot(currency, i))
        }
        (Unit::Lots(i), Unit::SharesPerLot(j)) if i == j => Some(Unit::Shares(i)),
        (Unit::CostPerLot(currency, i), Unit::Lots(j)) if i == j => Some(Unit::Money(currency)),
        _ => None,
    }
}

fn quotient(a: Unit, b: Unit) -> Option<Unit> {
    match (a, b) {
        (unit, Unit::Scalar) => Some(unit),
        (Unit::Money(c), Unit::Price(d, i)) if c == d => Some(Unit::Shares(i)),
        (Unit::Money(c), Unit::CostPerLot(d, i)) if c == d => Some(Unit::Lots(i)),
        (Unit::Shares(i), Unit::SharesPerLot(j)) if i == j => Some(Unit::Lots(i)),
        _ if a == b => Some(Unit::Scalar),
        _ => None,
    }
}
