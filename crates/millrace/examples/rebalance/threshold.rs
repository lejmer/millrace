//! One conditional query, shared by the example, VM cross-checks and cost probe.
use super::fund;
use millrace::{ColumnId, ScalarValue, ThresholdQuery, Unit};

pub fn query() -> ThresholdQuery {
    ThresholdQuery {
        root: fund::OUTPUTS[1],
        minimum: 1.into(),
        unit: Unit::Lots(fund::B),
        parameter: Some(fund::LOT_SIZE),
    }
}

pub fn background(wealth_ore: i64, price_ore: i64) -> [(ColumnId, ScalarValue); 4] {
    [
        (ColumnId(fund::WEALTH.0), ScalarValue::Integer(wealth_ore)),
        (
            ColumnId(fund::WEIGHT_A.0),
            ScalarValue::Ratio {
                numerator: 2,
                denominator: 5,
            },
        ),
        (
            ColumnId(fund::WEIGHT_B.0),
            ScalarValue::Ratio {
                numerator: 3,
                denominator: 10,
            },
        ),
        (ColumnId(fund::PRICE.0), ScalarValue::Integer(price_ore)),
    ]
}
