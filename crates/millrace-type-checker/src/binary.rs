use millrace_expression_ir::BinaryOperator;
use millrace_symbols::{NumberDomain, QuantityType, Unit, ValueType};

/// Resolve a signature without evaluating either operand. Division
/// produces an exact ratio and retains a guarded nonzero obligation.
pub(crate) fn binary_result_type(
    op: BinaryOperator,
    left: ValueType,
    right: ValueType,
) -> Option<ValueType> {
    let (ValueType::Quantity(a), ValueType::Quantity(b)) = (left, right) else {
        return None;
    };
    match op {
        BinaryOperator::Add | BinaryOperator::Subtract | BinaryOperator::Max => {
            (a == b).then_some(left)
        }
        BinaryOperator::Greater => (a == b).then_some(ValueType::Boolean),
        BinaryOperator::Multiply => {
            let unit = product_unit(a.unit, b.unit).or_else(|| product_unit(b.unit, a.unit))?;
            let domain = if a.domain == NumberDomain::Integer && b.domain == NumberDomain::Integer {
                NumberDomain::Integer
            } else {
                NumberDomain::Rational
            };
            Some(QuantityType { domain, unit }.into())
        }
        BinaryOperator::Divide => {
            Some(QuantityType::rational(quotient_unit(a.unit, b.unit)?).into())
        }
    }
}

fn product_unit(a: Unit, b: Unit) -> Option<Unit> {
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

fn quotient_unit(a: Unit, b: Unit) -> Option<Unit> {
    match (a, b) {
        (unit, Unit::Scalar) => Some(unit),
        (Unit::Money(c), Unit::Price(d, i)) if c == d => Some(Unit::Shares(i)),
        (Unit::Money(c), Unit::CostPerLot(d, i)) if c == d => Some(Unit::Lots(i)),
        (Unit::Shares(i), Unit::SharesPerLot(j)) if i == j => Some(Unit::Lots(i)),
        _ if a == b => Some(Unit::Scalar),
        _ => None,
    }
}
