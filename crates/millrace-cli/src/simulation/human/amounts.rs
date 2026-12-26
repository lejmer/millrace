use super::{L, View, clean};
use crate::presentation::quantity::decimal;
use millrace::dynamics::Value;

/// Only shorten unambiguous units. Compute the suffix index once per report.
pub(super) fn names(units: &[String], full: bool) -> Vec<String> {
    if full {
        return units.iter().map(|name| clean(name)).collect();
    }

    let mut counts = std::collections::BTreeMap::new();

    for unit in units {
        *counts.entry(unit.rsplit('.').next().unwrap()).or_insert(0usize) += 1;
    }

    units
        .iter()
        .map(|name| {
            let short = name.rsplit('.').next().unwrap();

            clean(if counts[short] == 1 {
                short
            } else {
                name
            })
        })
        .collect()
}

impl View<'_> {
    pub(super) fn unit(&self, id: u32) -> std::borrow::Cow<'_, str> {
        match self.units.get(id as usize) {
            Some(s) => std::borrow::Cow::Borrowed(s),
            None => std::borrow::Cow::Owned(format!("{} #{id}", self.label(L::Unit))),
        }
    }

    pub(super) fn money(&self, minor: i64, id: u32) -> String {
        let unit = self.unit(id);

        match self.report.scales.get(id as usize).copied().flatten() {
            Some(scale) => format!("{} {unit}", decimal(minor.into(), 1, scale.into())),
            None => format!("{minor} {unit} ({})", self.label(L::Storage)),
        }
    }

    pub(super) fn value(&self, value: Value) -> String {
        match value {
            Value::Bool(v) => v.to_string(),
            Value::Int(v) => v.to_string(),
            Value::Real(v) => v.to_string(),
            Value::Ratio { numerator, denominator } => decimal(numerator.into(), denominator.into(), 0),
            Value::Shares { asset, units } => format!("{units} {}", self.unit(asset)),
            Value::LotSize { asset, units } => format!("{units} {} {}", self.unit(asset), self.label(L::PerLot)),
            Value::Price { asset, unit, minor } => format!("{}/{}", self.money(minor, unit), self.unit(asset)),
            Value::Money { unit, minor } => self.money(minor, unit),
            Value::Account(i) => format!("{} #{i}", self.label(L::Account)),
        }
    }
}
