//! Uniform frequency quadrature for real inverse transforms.
//! Convention F(u) = integral exp(i u x) f(x) dx.
use super::{Failure, check};
use std::f64::consts::{PI, TAU};

type Pair = (f64, f64);

fn product((a, b): Pair, (c, d): Pair) -> Pair {
    (a * c - b * d, a * d + b * c)
}

/// Forward, unnormalised DFT. Caller owns the work buffer.
pub fn fft(values: &mut [Pair]) -> Result<(), Failure> {
    let n = values.len();

    if n < 2 || !n.is_power_of_two() {
        return Err(Failure::InvalidSettings);
    }

    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - n.trailing_zeros());

        if i < j {
            values.swap(i, j);
        }
    }

    for stage in 0..n.trailing_zeros() {
        let half = 1usize << stage;

        for k in 0..half {
            let (s, c) = (-PI * k as f64 / half as f64).sin_cos();

            for block in values.chunks_exact_mut(half * 2) {
                let (x, y) = block[k];

                let (a, b) = product(block[k + half], (c, s));

                block[k] = (check(x + a)?, check(y + b)?);
                block[k + half] = (check(x - a)?, check(y - b)?);
            }
        }
    }

    Ok(())
}

pub struct Grid {
    pub start: f64,
    pub frequency_step: f64,
}

impl Grid {
    /// Reconstruct N consecutive real samples from N nonnegative
    /// frequencies using conjugate symmetry and trapezoidal endpoints.
    /// Returns spatial step. Error from aliasing and tails is external.
    pub fn invert(
        &self,
        scratch: &mut [Pair],
        out: &mut [f64],
        mut transform: impl FnMut(f64) -> Result<Pair, Failure>,
    ) -> Result<f64, Failure> {
        let n = scratch.len();
        let du = self.frequency_step;

        if n < 2 || !n.is_power_of_two() || n != out.len() || du <= 0. || !self.start.is_finite() {
            return Err(Failure::InvalidSettings);
        }

        let dx = check(TAU / check(du * n as f64)?)?;

        if self.start + dx == self.start {
            return Err(Failure::Resolution);
        }

        check(self.start + dx * (n - 1) as f64)?;

        for (i, pair) in scratch.iter_mut().enumerate() {
            let u = i as f64 * du;

            let (s, c) = check(-self.start * u)?.sin_cos();

            let scale = if i == 0 || i == n - 1 {
                0.5
            } else {
                1.
            };

            *pair = product(transform(u)?, (scale * c, scale * s));
        }

        fft(scratch)?;

        for (value, &(x, _)) in out.iter_mut().zip(scratch.iter()) {
            *value = check(x * du / PI)?;
        }

        Ok(dx)
    }
}
