use millrace_numerics::{ArithmeticError, Rational};
use num_rational::BigRational;

fn bounded(value: BigRational) -> Result<Rational, ArithmeticError> {
    let n = i64::try_from(value.numer()).map_err(|_| ArithmeticError::Overflow)?;
    let d = i64::try_from(value.denom()).map_err(|_| ArithmeticError::Overflow)?;
    Rational::new(n, d)
}

#[test]
fn exact_results_and_overflows_match_an_unbounded_oracle() {
    let mut cases = Vec::new();
    for n in [
        i64::MIN,
        i64::MIN + 1,
        -17,
        -2,
        -1,
        0,
        1,
        2,
        17,
        i64::MAX - 1,
        i64::MAX,
    ] {
        for d in [1, 2, 3, 17, 1 << 62, i64::MAX - 1, i64::MAX] {
            let exact = BigRational::new(n.into(), d.into());
            let value = Rational::new(n, d).unwrap();
            assert_eq!(value.numerator(), i64::try_from(exact.numer()).unwrap());
            assert_eq!(value.denominator(), i64::try_from(exact.denom()).unwrap());
            assert_eq!(
                value.floor(),
                i64::try_from(exact.floor().to_integer()).unwrap()
            );
            cases.push((value, exact));
        }
    }

    for (a, x) in &cases {
        for (b, y) in &cases {
            assert_eq!(a.cmp(b), x.cmp(y));
            assert_eq!(a.checked_add(*b), bounded(x + y));
            assert_eq!(a.checked_sub(*b), bounded(x - y));
            assert_eq!(a.checked_mul(*b), bounded(x * y));
            let quotient = if y == &BigRational::from_integer(0.into()) {
                Err(ArithmeticError::DivisionByZero)
            } else {
                bounded(x / y)
            };
            assert_eq!(a.checked_div(*b), quotient);
        }
    }
}

#[test]
fn inputs_require_a_positive_denominator() {
    for d in [0, -1, i64::MIN] {
        assert_eq!(
            Rational::new(1, d),
            Err(ArithmeticError::NonPositiveDenominator)
        );
    }
}
