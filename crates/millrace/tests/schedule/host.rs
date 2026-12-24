//! Unscheduled control for testing arbitrary host edits and failed VM calls.
use super::scenario::{AMOUNT, CASH, CHECKER};
use millrace::{
    ColumnData, ColumnId, Currency, DeliveryPlan, Destination, EventPayload, ModelBuilder, ModelIr,
    PreparedModel, Simulation,
};
use std::error::Error;

pub fn unscheduled(model: ModelBuilder) -> ModelIr {
    let mut ir = model.into_ir();
    ir.checks.clear();
    ir
}

pub(crate) fn amount(report: &DeliveryPlan) -> i64 {
    let EventPayload::Money {
        currency: Currency::SEK,
        minor_units,
    } = report.payload
    else {
        unreachable!("checked SEK inbox")
    };
    minor_units
}

pub(crate) fn bind_checker<'a>(
    model: &'a PreparedModel<'_>,
    cash: i64,
    due: i64,
) -> Result<Simulation<'a>, Box<dyn Error>> {
    Ok(model
        .start(
            vec![CHECKER],
            [
                (ColumnId(CASH.0), ColumnData::Integer(Box::new([cash]))),
                (ColumnId(AMOUNT.0), ColumnData::Integer(Box::new([due]))),
            ],
            1,
        )
        .map_err(|e| format!("binding failed {e:?}"))?)
}

pub(crate) fn load_checker(
    run: &mut Simulation<'_>,
    cash: i64,
    due: i64,
) -> Result<(), Box<dyn Error>> {
    for (id, value) in [(CASH, cash), (AMOUNT, due)] {
        let Some(Destination::Integer([slot])) = run.input_mut(ColumnId(id.0)) else {
            return Err("invalid checker column".into());
        };
        *slot = value;
    }
    Ok(())
}
