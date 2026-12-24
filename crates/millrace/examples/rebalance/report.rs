use super::{fund, mandate};
use millrace::{
    ActivationError, Column, ColumnId, Diagnostic, EvalError, Rational, ScalarValue, Simulation,
};

pub fn percent(value: ScalarValue) -> String {
    let (n, d) = match value {
        ScalarValue::Integer(n) => (n, 1),
        ScalarValue::Ratio {
            numerator,
            denominator,
        } => (numerator, denominator),
        ScalarValue::Boolean(_) => unreachable!("fund fraction"),
    };
    let n = i128::from(n) * 100;
    let d = i128::from(d);
    if n % d == 0 {
        format!("{}%", n / d)
    } else {
        format!("{n}/{d}%")
    }
}

pub fn fraction(x: Rational) -> ScalarValue {
    ScalarValue::Ratio {
        numerator: x.numerator(),
        denominator: x.denominator(),
    }
}

pub fn describe(run: &Simulation<'_>, failure: ActivationError) -> String {
    let ActivationError::Evaluation(
        error @ EvalError::Requirement {
            row,
            instance,
            root,
            reference,
            left,
            right,
            ..
        },
    ) = failure
    else {
        return format!("activation failed {failure:?}");
    };
    let population = run.population();
    let detail = match reference.id {
        mandate::WEIGHTS => {
            let [a, b] = [fund::WEIGHT_A, fund::WEIGHT_B].map(|id| {
                let Some(Column::Rational(values)) = population.column(ColumnId(id.0)) else {
                    unreachable!("weight column")
                };
                percent(fraction(values[row]))
            });
            format!(
                "Weight A {a} plus weight B {b} gives {}. The limit is {}.",
                percent(left),
                percent(right)
            )
        }
        mandate::WEALTH => format!("Initial wealth must be positive. Received {left:?} in öre."),
        mandate::RETURN => format!(
            "Simple return on A must exceed -100%. Received {}.",
            percent(left)
        ),
        _ => format!("{error:?}"),
    };
    format!(
        "{} {:?}. Instance {}, output {}, premise {}@{}. {detail} No batch was published.",
        error.code().id(),
        error.outcome(),
        instance.0,
        root.0,
        reference.id.0,
        reference.revision
    )
}
