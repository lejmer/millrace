//! Small, bounded nonlinear least squares with a streaming QR update.
//! Each evaluation supplies the residual and its physical derivatives.
//! The caller owns the sample, its weights and the model's parameter order.
use super::{Failure, check};

pub mod dynamic;

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub lower: f64,
    pub upper: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Settings<const N: usize> {
    pub bounds: [Bounds; N],
    /// Tolerance on the projected gradient in box coordinates.
    pub tolerance: f64,
    /// Maximum number of complete residual and Jacobian evaluations.
    pub evaluations: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Active {
    Lower,
    Upper,
    Interior,
}

#[derive(Clone, Debug)]
pub struct Fit<const N: usize> {
    pub parameters: [f64; N],
    pub active: [Active; N],
    pub evaluations: usize,
    pub sum_squares: f64,
    pub projected_gradient: f64,
    /// Frobenius condition estimate of the box-scaled Jacobian.
    pub condition: f64,
    /// Inverse information for independent residuals normalized by
    /// known standard deviations. Omitted on the boundary.
    pub inverse_information: Option<[[f64; N]; N]>,
}

#[derive(Clone, Copy, Debug)]
pub struct Rejected {
    pub failure: Failure,
    pub evaluations: usize,
}

#[derive(Clone)]
struct System<const N: usize> {
    r: [[f64; N]; N],
    rhs: [f64; N],
    loss: f64,
}

impl<const N: usize> System<N> {
    fn new() -> Self {
        Self { r: [[0.; N]; N], rhs: [0.; N], loss: 0. }
    }

    /// Insert [row | target] into the upper triangle by Givens
    /// rotations. Do not square the condition number via normal equations.
    fn append(&mut self, mut row: [f64; N], mut target: f64) -> Result<(), Failure> {
        for i in 0..N {
            if row[i] == 0. {
                continue;
            }

            let r = check(self.r[i][i].hypot(row[i]))?;
            let c = self.r[i][i] / r;
            let s = row[i] / r;

            self.r[i][i] = r;

            for (a, b) in self.r[i][i + 1..].iter_mut().zip(&mut row[i + 1..]) {
                (*a, *b) = (c * *a + s * *b, c * *b - s * *a);
            }

            (self.rhs[i], target) = (c * self.rhs[i] + s * target, c * target - s * self.rhs[i]);
        }

        Ok(())
    }

    fn gradient(&self) -> [f64; N] {
        std::array::from_fn(|j| -(0..=j).map(|i| self.r[i][j] * self.rhs[i]).sum::<f64>())
    }

    fn solve(&self, mut rhs: [f64; N]) -> Result<[f64; N], Failure> {
        for i in (0..N).rev() {
            let terms = self.r[i][i + 1..].iter().zip(&rhs[i + 1..]).map(|(a, b)| a * b).sum::<f64>();

            rhs[i] = check((rhs[i] - terms) / self.r[i][i])?;
        }

        Ok(rhs)
    }

    fn information(&self, width: [f64; N], interior: bool) -> Result<(f64, [[f64; N]; N]), Failure> {
        let mut matrix = [[0.; N]; N];
        let norm = self.r.iter().flatten().fold(0.0_f64, |acc, &v| acc.hypot(v));
        let mut inverse_norm = 0.0_f64;

        for col in 0..N {
            let mut basis = [0.; N];

            basis[col] = 1.;

            let v = self.solve(basis)?;

            inverse_norm = v.iter().fold(inverse_norm, |acc, &x| acc.hypot(x));

            if !interior {
                continue;
            }

            for (i, row) in matrix.iter_mut().enumerate() {
                for (j, a) in row.iter_mut().enumerate() {
                    *a = check(*a + (v[i] * width[i]) * (v[j] * width[j]))?;
                }
            }
        }

        Ok((check(norm * inverse_norm)?, matrix))
    }

    fn scale(&self) -> f64 {
        self.r.iter().flatten().map(|x| x.abs()).fold(0., f64::max)
    }

    fn step(&self, blocked: [bool; N], damping: f64) -> Result<[f64; N], Failure> {
        let mut system = Self::new();

        for (row, &y) in self.r.iter().zip(&self.rhs) {
            let free = std::array::from_fn(|j| {
                if blocked[j] {
                    0.
                } else {
                    row[j]
                }
            });

            system.append(free, y)?;
        }

        for i in 0..N {
            let mut row = [0.; N];

            row[i] = damping;
            system.append(row, 0.)?;
        }

        system.solve(system.rhs)
    }
}

impl<const N: usize> Settings<N> {
    pub fn fit(
        self,
        initial: [f64; N],
        rows: usize,
        mut residual: impl FnMut(&[f64; N], usize) -> Result<(f64, [f64; N]), Failure>,
    ) -> Result<Fit<N>, Rejected> {
        let mut evaluations = 0;

        self.run(initial, rows, &mut residual, &mut evaluations)
            .map_err(|failure| Rejected { failure, evaluations })
    }

    fn run(
        self,
        mut x: [f64; N],
        rows: usize,
        residual: &mut impl FnMut(&[f64; N], usize) -> Result<(f64, [f64; N]), Failure>,
        evaluations: &mut usize,
    ) -> Result<Fit<N>, Failure> {
        let width = self.bounds.map(|b| b.upper - b.lower);

        if !(1..=16).contains(&N)
            || self.evaluations == 0
            || !self.tolerance.is_finite()
            || self.tolerance <= 0.
            || (0..N).any(|i| {
                width[i] <= 0.
                    || !width[i].is_finite()
                    || !(self.bounds[i].lower..=self.bounds[i].upper).contains(&x[i])
            })
        {
            return Err(Failure::InvalidSettings);
        }

        if rows < N {
            return Err(Failure::Insufficient);
        }

        let mut evaluate = |point: &[f64; N]| {
            if *evaluations >= self.evaluations {
                return Err(Failure::Budget(*evaluations));
            }

            *evaluations += 1;

            let mut system = System::<N>::new();
            let mut correction = 0.;

            for i in 0..rows {
                let (r, mut derivatives) = residual(point, i)?;

                let increment = check(r * r)? - correction;
                let next = check(system.loss + increment)?;

                correction = (next - system.loss) - increment;
                system.loss = next;

                for (a, w) in derivatives.iter_mut().zip(width) {
                    *a = check(*a * w)?;
                }

                system.append(derivatives, -r)?;
            }

            Ok(system)
        };

        let mut current = evaluate(&x)?;
        let mut lambda = 1e-3_f64;

        loop {
            let active = std::array::from_fn(|i| {
                if x[i] == self.bounds[i].lower {
                    Active::Lower
                } else if x[i] == self.bounds[i].upper {
                    Active::Upper
                } else {
                    Active::Interior
                }
            });

            let g = current.gradient();

            let blocked = std::array::from_fn(|i| {
                matches!(active[i], Active::Lower) && g[i] > 0. || matches!(active[i], Active::Upper) && g[i] < 0.
            });

            let mut projected_gradient = 0.0_f64;

            for (i, &v) in g.iter().enumerate() {
                if !blocked[i] {
                    projected_gradient = projected_gradient.max(check(v.abs())?);
                }
            }

            let scale = current.scale();

            if projected_gradient <= self.tolerance {
                if (0..N).any(|i| current.r[i][i].abs() <= scale * (rows as f64) * f64::EPSILON) {
                    return Err(Failure::NonIdentifiable);
                }

                let interior = active.iter().all(|a| *a == Active::Interior);

                let (condition, matrix) = current.information(width, interior)?;

                if condition * rows as f64 * f64::EPSILON >= 1. {
                    return Err(Failure::NonIdentifiable);
                }

                let inverse_information = interior.then_some(matrix);

                return Ok(Fit {
                    condition,
                    parameters: x,
                    active,
                    evaluations: *evaluations,
                    sum_squares: current.loss,
                    projected_gradient,
                    inverse_information,
                });
            }

            let step = current.step(blocked, check(scale * lambda)?)?;

            if step.iter().any(|s| !s.is_finite()) {
                return Err(Failure::NonFinite);
            }

            let candidate = std::array::from_fn(|i| {
                let b = self.bounds[i];

                (x[i] + width[i] * step[i]).clamp(b.lower, b.upper)
            });

            if candidate == x {
                return Err(Failure::Resolution);
            }

            let trial = evaluate(&candidate)?;

            if trial.loss < current.loss {
                x = candidate;
                current = trial;
                lambda = (lambda * 0.25).max(1e-12);
            } else {
                lambda *= 4.;
            }
        }
    }
}
