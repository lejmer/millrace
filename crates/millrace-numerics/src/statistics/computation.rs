//! Ordered, explicit selection. A representation belongs to a specific
//! target revision, including its inputs and change-of-measure assumptions.
use super::{Estimate, Failure, Settings, check};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Method {
    Analytic,
    Fourier,
    Quadrature,
    BackwardEquation,
    Conditional,
    RandomizedLattice,
    MonteCarlo,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Target {
    pub revision: [u8; 32],
    pub measure: [u8; 32],
    pub numeraire: [u8; 32],
}

pub struct Representation<T> {
    pub target: Target,
    pub method: Method,
    pub premises: Box<[[u8; 32]]>,
    pub implementation: T,
}

impl Target {
    /// Select only an admitted representation. Evaluation failure never
    /// advances to another method. Slice order breaks ties within a method.
    pub fn select<'a, T>(
        self,
        allowed: &[Method],
        alternatives: &'a [Representation<T>],
        mut established: impl FnMut(&[u8; 32]) -> bool,
    ) -> Result<&'a Representation<T>, Failure> {
        for &method in allowed {
            for candidate in alternatives {
                if candidate.target == self
                    && candidate.method == method
                    && candidate.premises.iter().all(&mut established)
                {
                    return Ok(candidate);
                }
            }
        }

        Err(Failure::InvalidSettings)
    }
}

impl Settings {
    /// Certified bracket half-width under the supplied continuity premise.
    pub fn root(self, mut f: impl FnMut(f64) -> Result<f64, Failure>) -> Result<Estimate, Failure> {
        self.validate()?;

        let (mut a, mut b) = (self.lower, self.upper);

        let mut sign = false;

        for evaluations in 1..=self.evaluations {
            let x = match evaluations {
                1 => a,
                2 => b,
                _ => a + 0.5 * (b - a),
            };

            if evaluations > 2 && (x == a || x == b) {
                return Err(Failure::Resolution);
            }

            let y = check(f(x)?)?;

            if y == 0. {
                return Ok(Estimate { value: x, error_estimate: 0., evaluations });
            }

            if evaluations == 1 {
                sign = y.is_sign_positive();
                continue;
            }

            if y.is_sign_positive() == sign {
                if evaluations == 2 {
                    return Err(Failure::InvalidSettings);
                }

                a = x;
            } else {
                b = x;
            }

            let value = a + 0.5 * (b - a);
            let error_estimate = (value - a).max(b - value);

            if error_estimate <= self.tolerance {
                return Ok(Estimate { value, error_estimate, evaluations });
            }
        }

        Err(Failure::Budget(self.evaluations))
    }
}
