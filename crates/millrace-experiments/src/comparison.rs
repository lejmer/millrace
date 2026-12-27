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
    baseline: i128,
    alternative: i128,
    sum: i128,
    origin: i128,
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

        next.baseline = next.baseline.checked_add(baseline).ok_or(Fault::Balance)?;
        next.alternative = next.alternative.checked_add(alternative).ok_or(Fault::Balance)?;
        next.sum = next.sum.checked_add(delta).ok_or(Fault::Balance)?;

        // Translation does not change variance. Shift before conversion
        // to retain unit differences around a very large common effect.
        if self.count == 0 {
            next.origin = delta;
        }

        let centered = delta
            .checked_sub(next.origin)
            .map_or_else(|| delta as f64 - next.origin as f64, |v| v as f64);

        next.delta.push(n, centered)?;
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
            baseline: self.baseline as f64 / n,
            alternative: self.alternative as f64 / n,
            difference: self.sum as f64 / n,
            standard_error: (self.count > 1).then(|| self.delta.finish(n).standard_error),
            unchanged: self.unchanged,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_means_at_tolerance_boundaries_and_small_variance_on_large_changes() {
        let mut sample = Paired::default();

        for n in [0, 0, 1, -312] {
            sample.observe(0, n).unwrap();
        }

        assert_eq!(sample.effect().unwrap().difference, -77.75);

        let mut sample = Paired::default();

        for n in [1i128 << 84, (1i128 << 84) + 2] {
            sample.observe(0, n).unwrap();
        }

        assert_eq!(sample.effect().unwrap().standard_error, Some(1.));
    }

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

pub mod accuracy;
