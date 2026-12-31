//! Error in a replacement's baseline and policy response. Each observation
//! is one complete quartet at the same random address.
use super::{Paired, Verdict};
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
}

#[derive(Default, Clone, Copy)]
pub struct Errors {
    pub baseline: Paired,
    pub response: Paired,
}

impl Errors {
    /// Conformance of the measured quartets. The two budgets cover
    /// baseline and response error respectively.
    pub fn assess(&self, limits: Tolerance, scale: u8, bounds: [f64; 2]) -> Verdict {
        use millrace_numerics::tolerance::{Agreement, Reference, compare};

        let count = self.baseline.count;

        if !limits.valid()
            || count == 0
            || count != self.response.count
            || bounds.iter().any(|b| !b.is_finite() || *b < 0.)
        {
            return Verdict::Inconclusive;
        }

        let mean = || Reference::Mean { count, scale };

        let (reference, limit) = match limits.baseline {
            Limit::Absolute(n) => (mean(), n),
            Limit::Percent(n) => (Reference::Percent { total: self.baseline.baseline }, n),
        };

        match (
            compare(self.baseline.sum, reference, bounds[0], limit),
            compare(self.response.sum, mean(), bounds[1], limits.response),
        ) {
            (Agreement::Outside, _) | (_, Agreement::Outside) => Verdict::Different,
            (Agreement::Within, Agreement::Within) => Verdict::Equivalent,
            _ => Verdict::Inconclusive,
        }
    }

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

        let response = s.response.effect().unwrap();

        assert_eq!(response.difference, 1.);
        assert_eq!(response.standard_error, Some(0.));

        let mut limit = Tolerance { baseline: Limit::Absolute(3.), response: 0.01 };

        assert_eq!(s.assess(limit, 2, [0.; 2]), Verdict::Equivalent);
        limit.response = 0.;
        assert_eq!(s.assess(limit, 2, [0.; 2]), Verdict::Different);
        limit.baseline = Limit::Percent(5.);

        let mut zero = Errors::default();

        zero.observe([0; 2], [0; 2]).unwrap();

        assert_eq!(zero.assess(limit, 0, [0.; 2]), Verdict::Inconclusive);
    }
}
