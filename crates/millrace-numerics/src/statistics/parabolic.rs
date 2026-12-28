//! One-dimensional backward valuation in time to maturity. A fully implicit
//! monotone stencil handles a time- and state-dependent diffusion generator.
use super::{Failure, check};

pub struct Mesh {
    pub start: f64,
    pub spacing: f64,
    pub horizon: f64,
    pub steps: usize,
}

#[derive(Clone, Copy)]
pub struct Generator {
    pub drift: f64,
    pub variance: f64,
    pub killing: f64,
    pub source: f64,
}

impl Mesh {
    /// Terminal values on input, present values on success. Boundary
    /// values are supplied at the new time level. Both buffers are
    /// provisional on failure. Work O(steps * nodes), storage O(nodes).
    pub fn evolve(
        &self,
        values: &mut [f64],
        upper: &mut [f64],
        mut boundary: impl FnMut(f64) -> Result<(f64, f64), Failure>,
        mut generator: impl FnMut(f64, f64) -> Result<Generator, Failure>,
    ) -> Result<(), Failure> {
        let n = values.len();
        let dx = self.spacing;
        let dt = self.horizon / self.steps as f64;

        if n < 3
            || upper.len() != n
            || !(dt > 0. && dt.is_finite() && dx > 0. && dx.is_finite())
            || self.steps > 1 << 30
        {
            return Err(Failure::InvalidSettings);
        }

        let end = check(self.start + dx * (n - 1) as f64)?;

        if self.start + dx == self.start || end - dx == end || dx * dx == 0. || !(dx * dx).is_finite() {
            return Err(Failure::Resolution);
        }

        for &v in values.iter() {
            check(v)?;
        }

        for step in 1..=self.steps {
            let t = if step == self.steps {
                self.horizon
            } else {
                step as f64 * dt
            };

            let (left, right) = boundary(t)?;

            values[0] = check(left)?;
            values[n - 1] = check(right)?;
            upper[0] = 0.;

            for i in 1..n - 1 {
                let g = generator(t, self.start + i as f64 * dx)?;

                if g.variance < 0. || !g.drift.is_finite() || check(1. + dt * g.killing)? <= 0. {
                    return Err(Failure::InvalidSettings);
                }

                // Upwind the drift in generator direction. Nonnegative
                // off-diagonal rates keep the linear system an M-matrix.
                let diffusion = 0.5 * g.variance / (dx * dx);
                let a = dt * (diffusion + (-g.drift).max(0.) / dx);
                let c = dt * (diffusion + g.drift.max(0.) / dx);
                let pivot = check(1. + dt * g.killing + c + a * (1. - upper[i - 1]))?;

                if pivot <= 0. {
                    return Err(Failure::Resolution);
                }

                upper[i] = check(c / pivot)?;
                values[i] = check((values[i] + dt * g.source + a * values[i - 1]) / pivot)?;
            }

            for i in (1..n - 1).rev() {
                values[i] = check(values[i] + upper[i] * values[i + 1])?;
            }
        }

        Ok(())
    }
}
