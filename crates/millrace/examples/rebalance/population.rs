//! Small example input format. The first nine fields are sufficient.
//! Additional fixture fields are never parsed as model inputs.
use std::error::Error;

use millrace::{ColumnData, ColumnId, InstanceId, Rational};

use super::fund;

pub(super) struct Decisions<'a> {
    pub instances: Vec<InstanceId>,
    pub columns: Vec<(ColumnId, ColumnData)>,
    pub labels: Vec<&'a str>,
}

pub(super) fn read(csv: &str) -> Result<Decisions<'_>, Box<dyn Error>> {
    let mut lines = csv.lines();
    let header = "case_id,wealth_ore,weight_a_bp,weight_b_bp,return_a_num,return_a_den,price_b_ore,shares_per_lot,venue_open";
    if !lines
        .next()
        .is_some_and(|s| s.split(',').take(9).eq(header.split(',')))
    {
        return Err(format!("expected input columns {header}").into());
    }
    let mut labels = Vec::new();
    let mut instances = Vec::new();
    let mut wealth = Vec::new();
    let mut a = Vec::new();
    let mut b = Vec::new();
    let mut returns = Vec::new();
    let mut prices = Vec::new();
    let mut sizes = Vec::new();
    let mut open = Vec::new();
    for (row, line) in lines.enumerate() {
        let mut fields = line.split(',');
        let mut next = || {
            fields
                .next()
                .ok_or_else(|| format!("incomplete row {}", row + 2))
        };
        let ratio = |n, d| {
            Rational::new(n, d)
                .map_err(|error| format!("invalid ratio at row {} ({error:?})", row + 2))
        };
        labels.push(next()?);
        instances.push(InstanceId(row as u64 + 1));
        wealth.push(next()?.parse()?);
        a.push(ratio(next()?.parse()?, 10_000)?);
        b.push(ratio(next()?.parse()?, 10_000)?);
        returns.push(ratio(next()?.parse()?, next()?.parse()?)?);
        prices.push(next()?.parse()?);
        sizes.push(next()?.parse()?);
        open.push(next()?.parse()?);
    }
    let columns = vec![
        (
            ColumnId(fund::WEALTH.0),
            ColumnData::Integer(wealth.into_boxed_slice()),
        ),
        (
            ColumnId(fund::WEIGHT_A.0),
            ColumnData::Rational(a.into_boxed_slice()),
        ),
        (
            ColumnId(fund::WEIGHT_B.0),
            ColumnData::Rational(b.into_boxed_slice()),
        ),
        (
            ColumnId(fund::RETURN_A.0),
            ColumnData::Rational(returns.into_boxed_slice()),
        ),
        (
            ColumnId(fund::PRICE.0),
            ColumnData::Integer(prices.into_boxed_slice()),
        ),
        (
            ColumnId(fund::LOT_SIZE.0),
            ColumnData::Integer(sizes.into_boxed_slice()),
        ),
        (
            ColumnId(fund::OPEN.0),
            ColumnData::Boolean(open.into_boxed_slice()),
        ),
    ];
    Ok(Decisions {
        instances,
        columns,
        labels,
    })
}
