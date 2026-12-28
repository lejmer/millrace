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
    transform(values, |half, k| twiddle(k, half), false)
}

fn twiddle(k: usize, half: usize) -> Pair {
    let (s, c) = (-PI * k as f64 / half as f64).sin_cos();

    (c, s)
}

fn transform(values: &mut [Pair], rotation: impl Fn(usize, usize) -> Pair, prepared: bool) -> Result<(), Failure> {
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

        if prepared && n >= 8192 {
            for block in values.chunks_exact_mut(half * 2) {
                for k in 0..half {
                    butterfly(block, k, half, rotation(half, k))?
                }
            }

            continue;
        }

        for k in 0..half {
            let phase = rotation(half, k);

            for block in values.chunks_exact_mut(half * 2) {
                butterfly(block, k, half, phase)?;
            }
        }
    }

    Ok(())
}

#[inline]
fn butterfly(block: &mut [Pair], k: usize, half: usize, phase: Pair) -> Result<(), Failure> {
    let (x, y) = block[k];

    let (a, b) = product(block[k + half], phase);

    block[k] = (check(x + a)?, check(y + b)?);
    block[k + half] = (check(x - a)?, check(y - b)?);

    Ok(())
}

#[derive(Clone, Copy)]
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
        let dx = self.validate(scratch.len(), out.len())?;

        for (i, pair) in scratch.iter_mut().enumerate() {
            let u = i as f64 * self.frequency_step;

            *pair = product(transform(u)?, self.phase(i, out.len())?);
        }

        fft(scratch)?;
        self.publish(scratch, out)?;

        Ok(dx)
    }

    fn validate(&self, n: usize, len: usize) -> Result<f64, Failure> {
        let du = self.frequency_step;

        if n < 2 || !n.is_power_of_two() || n != len || du <= 0. || !self.start.is_finite() {
            return Err(Failure::InvalidSettings);
        }

        let dx = check(TAU / check(du * n as f64)?)?;

        if self.start + dx == self.start || dx <= 0. {
            return Err(Failure::Resolution);
        }

        check(self.start + dx * (n - 1) as f64)?;

        Ok(dx)
    }

    fn phase(&self, i: usize, n: usize) -> Result<Pair, Failure> {
        let u = i as f64 * self.frequency_step;

        let (s, c) = check(-self.start * u)?.sin_cos();

        let scale = if i == 0 || i == n - 1 {
            0.5
        } else {
            1.
        };

        Ok((scale * c, scale * s))
    }

    fn publish(&self, scratch: &[Pair], out: &mut [f64]) -> Result<(), Failure> {
        let du = self.frequency_step;

        for (value, &(x, _)) in out.iter_mut().zip(scratch.iter()) {
            *value = check(x * du / PI)?;
        }

        Ok(())
    }

    /// Cache only geometry. Market or parameter edits never invalidate
    /// rotations. The caller budgets 24 bytes per frequency.
    pub fn prepare(self, n: usize, bytes: usize) -> Result<Prepared, Failure> {
        let step = self.validate(n, n)?;

        if n > bytes / 24 {
            return Err(Failure::Budget(0));
        }

        let mut phases = Vec::new();
        let mut roots = Vec::new();

        phases.try_reserve_exact(n).map_err(|_| Failure::Budget(0))?;
        roots.try_reserve_exact(n / 2).map_err(|_| Failure::Budget(0))?;

        for i in 0..n {
            phases.push(self.phase(i, n)?)
        }

        for i in 0..n / 2 {
            roots.push(twiddle(i, n / 2))
        }

        Ok(Prepared { grid: self, step, phases, roots })
    }
}

pub struct Prepared {
    grid: Grid,
    step: f64,
    phases: Vec<Pair>,
    roots: Vec<Pair>,
}

impl Prepared {
    pub fn step(&self) -> f64 {
        self.step
    }

    pub fn invert(
        &self,
        scratch: &mut [Pair],
        out: &mut [f64],
        mut sample: impl FnMut(usize, f64) -> Result<Pair, Failure>,
    ) -> Result<(), Failure> {
        let n = self.phases.len();

        if scratch.len() != n || out.len() != n {
            return Err(Failure::InvalidSettings);
        }

        for (i, (dst, &phase)) in scratch.iter_mut().zip(&self.phases).enumerate() {
            *dst = product(sample(i, i as f64 * self.grid.frequency_step)?, phase);
        }

        transform(scratch, |half, k| self.roots[k * (n / 2 / half)], true)?;

        self.grid.publish(scratch, out)
    }
}
