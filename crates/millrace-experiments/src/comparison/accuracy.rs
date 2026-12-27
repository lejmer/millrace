//! Error in a replacement's baseline and policy response. Each observation
//! is one complete quartet at the same random address.
use super::{Effect, Paired, Verdict};
use millrace_diagnostics::dynamics::{Failure, Fault};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Limit {
    Absolute(f64),
    Percent(f64),
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Tolerance {
    pub baseline: Limit,
    pub response: f64,
}

impl Tolerance {
    pub fn valid(self) -> bool {
        let (Limit::Percent(n) | Limit::Absolute(n)) = self.baseline;

        n.is_finite() && n >= 0.0 && self.response.is_finite() && self.response >= 0.0
    }

    /// Compare point estimates in display units. A relative limit on a
    /// zero reference does not define equivalence.
    pub fn assess(self, base: Effect, response: Effect, scale: u8) -> Verdict {
        if !self.valid() || base.pairs == 0 || base.pairs != response.pairs {
            return Verdict::Inconclusive;
        }

        let factor = 10f64.powi(i32::from(scale));

        let baseline = match self.baseline {
            Limit::Absolute(n) => Some(base.difference.abs() / factor <= n),
            Limit::Percent(_) if base.baseline == 0. => None,
            Limit::Percent(n) => Some(100. * base.difference.abs() / base.baseline.abs() <= n),
        };

        if response.difference.abs() / factor > self.response || baseline == Some(false) {
            Verdict::Different
        } else if baseline.is_none() {
            Verdict::Inconclusive
        } else {
            Verdict::Equivalent
        }
    }
}

#[derive(Default, Clone, Copy)]
pub struct Errors {
    pub baseline: Paired,
    pub response: Paired,
}

impl Errors {
    pub fn observe(&mut self, reference: [i128; 2], replacement: [i128; 2]) -> Result<(), Failure> {
        let contrast = |[a, b]: [i128; 2]| b.checked_sub(a).ok_or(Fault::Balance);
        let mut next = *self;

        next.baseline.observe(reference[0], replacement[0])?;
        next.response.observe(contrast(reference)?, contrast(replacement)?)?;
        *self = next;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_error_pairs_before_conversion_and_checks_zero_and_boundaries() {
        let mut s = Errors::default();

        for n in [1i128 << 60, 1i128 << 61] {
            s.observe([n, n + 500], [n + 300, n + 801]).unwrap();
        }

        let base = s.baseline.effect().unwrap();
        let response = s.response.effect().unwrap();

        assert_eq!(response.difference, 1.);
        assert_eq!(response.standard_error, Some(0.));

        let mut limit = Tolerance { baseline: Limit::Absolute(3.), response: 0.01 };

        assert_eq!(limit.assess(base, response, 2), Verdict::Equivalent);
        limit.response = 0.;
        assert_eq!(limit.assess(base, response, 2), Verdict::Different);
        limit.baseline = Limit::Percent(5.);

        let zero = Effect { baseline: 0., difference: 0., ..base };

        assert_eq!(limit.assess(zero, zero, 0), Verdict::Inconclusive);
    }
}
