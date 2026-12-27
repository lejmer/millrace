//! Client-independent comparison semantics. A contrast is alternative
//! minus baseline. Preserve pairing until after subtraction.
mod periods;

use crate::dynamics::Moments;
use millrace_diagnostics::dynamics::{Failure, Fault};
pub use periods::{Aggregation, Totals};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Identical,
    Equivalent,
    Different,
    Incomparable,
    Inconclusive,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Effect {
    pub pairs: u64,
    pub baseline: f64,
    pub alternative: f64,
    pub difference: f64,
    /// Absent for one pair, even when both observations are identical.
    pub standard_error: Option<f64>,
    pub unchanged: u64,
}

#[derive(Default, Clone, Copy)]
pub struct Paired {
    count: u64,
    unchanged: u64,
    baseline: Moments,
    alternative: Moments,
    delta: Moments,
}

impl Paired {
    /// Inputs share a checked unit and aggregation. Subtract storage
    /// integers before conversion so a one-cent effect survives large stocks.
    pub fn observe(&mut self, baseline: i128, alternative: i128) -> Result<(), Failure> {
        let delta = alternative.checked_sub(baseline).ok_or(Fault::Balance)?;
        let mut next = *self;

        if next.count >= 1 << 53 {
            return Err(Fault::Exhausted.into());
        }

        next.count += 1;
        next.unchanged += u64::from(delta == 0);

        let n = next.count as f64;

        next.baseline.push(n, baseline as f64)?;
        next.alternative.push(n, alternative as f64)?;
        next.delta.push(n, delta as f64)?;
        *self = next;

        Ok(())
    }

    pub fn effect(&self) -> Option<Effect> {
        if self.count == 0 {
            return None;
        }

        let n = self.count as f64;

        Some(Effect {
            pairs: self.count,
            baseline: self.baseline.mean(),
            alternative: self.alternative.mean(),
            difference: self.delta.mean(),
            standard_error: (self.count > 1).then(|| self.delta.finish(n).standard_error),
            unchanged: self.unchanged,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_contrast_then_paired_uncertainty() {
        let mut sample = Paired::default();

        assert!(sample.effect().is_none());
        sample.observe(1 << 90, (1 << 90) + 1).unwrap();

        let first = sample.effect().unwrap();

        assert_eq!(first.difference, 1.);
        assert!(first.standard_error.is_none());
        assert!(sample.observe(i128::MIN, 1).is_err());
        sample.observe(30, 33).unwrap();

        let effect = sample.effect().unwrap();

        assert_eq!(effect.pairs, 2);
        assert_eq!(effect.difference, 2.);
        assert_eq!(effect.standard_error, Some(1.));
    }
}
