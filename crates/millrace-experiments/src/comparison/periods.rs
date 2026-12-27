//! Constant storage per scalar request across any number of completed periods.
use crate::series::{Sample, Source};
use millrace_diagnostics::dynamics::Fault;
use millrace_symbols::dynamics::Value;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Aggregation {
    Sum,
    Close,
}

impl Aggregation {
    pub fn for_source(source: Source) -> Result<Self, Fault> {
        use Source::*;

        match source {
            Balance(_) | State(_) | Supply(_) | Position(_) | Principal(_) | Observation { .. } => Ok(Self::Close),
            Traffic(_) | Accepted(_) | Rejected(_) | Quantity(_) | Amount(_) | Sold(_) | Sales(_) | Volume(_)
            | Traded(_) | Paid(_) | Received(_) | Refusals(_) | Deliveries(_) => Ok(Self::Sum),
            Members { .. } | StateMembers { .. } | Distribution { .. } | ActiveDistribution { .. } => {
                Err(Fault::Incompatible)
            }
        }
    }
}

pub struct Totals {
    pub values: Vec<Option<i128>>,
    modes: Vec<Aggregation>,
}

impl Totals {
    pub fn new(modes: Vec<Aggregation>) -> Self {
        Self { values: vec![None; modes.len()], modes }
    }

    pub fn record(&mut self, s: Sample) -> Result<(), Fault> {
        let target = self.values.get_mut(s.request).ok_or(Fault::Missing)?;

        let value = match s.value {
            Some(
                Value::Int(n)
                | Value::Money { minor: n, .. }
                | Value::Shares { units: n, .. }
                | Value::Price { minor: n, .. }
                | Value::LotSize { units: n, .. },
            ) => i128::from(n),
            None if self.modes[s.request] == Aggregation::Close => {
                *target = None;

                return Ok(());
            }
            _ => return Err(Fault::Type),
        };

        *target = Some(match self.modes[s.request] {
            Aggregation::Sum => target.unwrap_or(0).checked_add(value).ok_or(Fault::Balance)?,
            Aggregation::Close => value,
        });

        Ok(())
    }
}
