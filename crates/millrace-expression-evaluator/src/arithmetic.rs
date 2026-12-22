use millrace_expression_ir::BinaryOperator;
use millrace_numerics::{ArithmeticError, Rational};
use millrace_symbols::{NumberDomain, ScalarValue, ValueType};

pub(super) fn scalar(value: Rational) -> ScalarValue {
    ScalarValue::Ratio {
        numerator: value.numerator(),
        denominator: value.denominator(),
    }
}

pub(super) fn rational(value: ScalarValue) -> Result<Rational, ArithmeticError> {
    match value {
        ScalarValue::Integer(n) => Ok(n.into()),
        ScalarValue::Ratio {
            numerator,
            denominator,
        } => Rational::new(numerator, denominator),
        ScalarValue::Boolean(_) => unreachable!("checked numeric operand"),
    }
}

pub(super) fn normalise(value: ScalarValue, ty: ValueType) -> Result<ScalarValue, ArithmeticError> {
    if let ValueType::Quantity(q) = ty
        && q.domain == NumberDomain::Rational
    {
        return rational(value).map(scalar);
    }
    Ok(value)
}

pub(super) fn binary(
    op: BinaryOperator,
    left: ScalarValue,
    right: ScalarValue,
) -> Result<ScalarValue, ArithmeticError> {
    use BinaryOperator::{Add, Divide, Greater, Max, Multiply, Subtract};
    if let (ScalarValue::Integer(a), ScalarValue::Integer(b)) = (left, right) {
        let n = match op {
            Add => a.checked_add(b),
            Subtract => a.checked_sub(b),
            Multiply => a.checked_mul(b),
            Max => Some(a.max(b)),
            Greater => return Ok(ScalarValue::Boolean(a > b)),
            Divide => return Rational::from(a).checked_div(b.into()).map(scalar),
        };
        return n.map(ScalarValue::Integer).ok_or(ArithmeticError::Overflow);
    }
    let a = rational(left)?;
    let b = rational(right)?;
    Ok(scalar(match op {
        Add => a.checked_add(b)?,
        Subtract => a.checked_sub(b)?,
        Multiply => a.checked_mul(b)?,
        Divide => a.checked_div(b)?,
        Max => a.max(b),
        Greater => return Ok(ScalarValue::Boolean(a > b)),
    }))
}
