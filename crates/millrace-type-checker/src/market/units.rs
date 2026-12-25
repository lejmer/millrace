//! Check C * X = R by comparing numerator * X with denominator * R.
//! The joint domain has two nominal base dimensions. Each product
//! contains at most two currency and two instrument factors per side.
use millrace_diagnostics::dynamics::Fault;
use millrace_symbols::{
    dynamics::Kind,
    market::{Constraint, Unknown},
};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Basis {
    Currency(u32),
    Instrument(u32),
}

fn add(powers: &mut BTreeMap<Basis, i8>, kind: Kind, power: i8) -> Result<(), Fault> {
    match kind {
        Kind::Int => {}
        Kind::Money(i) => *powers.entry(Basis::Currency(i)).or_default() += power,
        Kind::Shares(i) => *powers.entry(Basis::Instrument(i)).or_default() += power,
        Kind::Price { unit, asset } => {
            *powers.entry(Basis::Currency(unit)).or_default() += power;
            *powers.entry(Basis::Instrument(asset)).or_default() -= power;
        }
        _ => return Err(Fault::RowDimension),
    }

    Ok(())
}

pub(super) fn check_row(row: &Constraint, variables: &[Unknown]) -> Result<(), Fault> {
    let mut coefficients = BTreeMap::new();

    for c in &row.coefficient_units {
        if coefficients.insert(c.variable, (c.numerator, c.denominator)).is_some() {
            return Err(Fault::Duplicate);
        }
    }

    for &(i, _) in &row.terms {
        let (num, den) = coefficients.remove(&i).unwrap_or((Kind::Int, Kind::Int));

        let mut powers = BTreeMap::new();

        add(&mut powers, variables[i as usize].unit, 1)?;
        add(&mut powers, num, 1)?;
        add(&mut powers, den, -1)?;
        add(&mut powers, row.unit, -1)?;

        if powers.values().any(|&p| p != 0) {
            return Err(Fault::RowDimension);
        }
    }

    if !coefficients.is_empty() {
        return Err(Fault::Missing);
    }

    Ok(())
}
