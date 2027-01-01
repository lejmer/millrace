//! Dimensioned streaming QR. Allocate scratch once per start and reuse it
//! across all rows, Jacobian evaluations and damping trials.
use super::{Active, Bounds, Failure, Rejected, check};

#[derive(Debug)]
pub struct Solution {
    pub parameters: Vec<f64>,
    pub active: Vec<Active>,
    pub evaluations: usize,
    pub sum_squares: f64,
    pub projected_gradient: f64,
    pub condition: f64,
    pub inverse_information: Option<Vec<Vec<f64>>>,
}

pub type Residual<'a> = dyn FnMut(&[f64], usize, &mut [f64]) -> Result<f64, Failure> + 'a;

pub struct Search {
    pub bounds: Vec<Bounds>,
    pub starts: Vec<Vec<f64>>,
    pub tolerance: f64,
    pub evaluations: usize,
}

struct Information {
    condition: f64,
    inverse_information: Option<Vec<Vec<f64>>>,
}

struct System {
    r: Vec<f64>,
    rhs: Vec<f64>,
    loss: f64,
}

impl System {
    fn new(n: usize) -> Result<Self, Failure> {
        let size = n.checked_mul(n).ok_or(Failure::InvalidSettings)?;
        let mut r = Vec::new();

        r.try_reserve_exact(size).map_err(|_| Failure::InvalidSettings)?;
        r.resize(size, 0.);

        Ok(Self { r, rhs: vec![0.; n], loss: 0. })
    }

    fn reset(&mut self) {
        self.r.fill(0.);
        self.rhs.fill(0.);
        self.loss = 0.;
    }

    /// Insert [row | target] into the upper triangle by Givens
    /// rotations. Do not square the condition number via normal equations.
    fn append(&mut self, row: &mut [f64], mut target: f64) -> Result<(), Failure> {
        let n = row.len();

        for (i, upper) in self.r.chunks_exact_mut(n).enumerate() {
            if row[i] == 0. {
                continue;
            }

            let r = check(upper[i].hypot(row[i]))?;
            let c = upper[i] / r;
            let s = row[i] / r;

            upper[i] = r;

            for (a, b) in upper[i + 1..].iter_mut().zip(&mut row[i + 1..]) {
                (*a, *b) = (c * *a + s * *b, c * *b - s * *a);
            }

            (self.rhs[i], target) = (c * self.rhs[i] + s * target, c * target - s * self.rhs[i]);
        }

        Ok(())
    }

    fn solve(&self, rhs: &mut [f64]) -> Result<(), Failure> {
        for (i, row) in self.r.chunks_exact(rhs.len()).enumerate().rev() {
            let terms = row[i + 1..].iter().zip(&rhs[i + 1..]).map(|(a, b)| a * b).sum::<f64>();

            rhs[i] = check((rhs[i] - terms) / row[i])?;
        }

        Ok(())
    }

    fn information(&self, width: &[f64], interior: bool, v: &mut [f64]) -> Result<Information, Failure> {
        let n = width.len();
        let mut matrix = interior.then(|| vec![vec![0.; n]; n]);
        let norm = self.r.iter().fold(0.0_f64, |acc, &v| acc.hypot(v));
        let mut inverse_norm = 0.0_f64;

        for col in 0..n {
            v.fill(0.);
            v[col] = 1.;
            self.solve(v)?;
            inverse_norm = v.iter().fold(inverse_norm, |acc, &x| acc.hypot(x));

            if let Some(matrix) = &mut matrix {
                for (i, row) in matrix.iter_mut().enumerate() {
                    for (j, a) in row.iter_mut().enumerate() {
                        *a = check(*a + (v[i] * width[i]) * (v[j] * width[j]))?;
                    }
                }
            }
        }

        Ok(Information {
            condition: check(norm * inverse_norm)?,
            inverse_information: matrix,
        })
    }

    fn step(&self, system: &mut Self, blocked: &[bool], damping: f64, scratch: &mut [f64]) -> Result<(), Failure> {
        system.reset();

        for (row, &y) in self.r.chunks_exact(blocked.len()).zip(&self.rhs) {
            for (j, x) in scratch.iter_mut().enumerate() {
                *x = if blocked[j] {
                    0.
                } else {
                    row[j]
                };
            }

            system.append(scratch, y)?;
        }

        for i in 0..scratch.len() {
            scratch.fill(0.);
            scratch[i] = damping;
            system.append(scratch, 0.)?;
        }

        scratch.copy_from_slice(&system.rhs);

        system.solve(scratch)
    }
}

impl Search {
    pub fn fit(&self, initial: &[f64], rows: usize, residual: &mut Residual<'_>) -> Result<Solution, Rejected> {
        let mut evaluations = 0;

        self.run(initial, rows, residual, &mut evaluations)
            .map_err(|failure| Rejected { failure, evaluations })
    }

    fn run(
        &self,
        initial: &[f64],
        rows: usize,
        residual: &mut Residual<'_>,
        evaluations: &mut usize,
    ) -> Result<Solution, Failure> {
        let n = self.bounds.len();
        let mut x = initial.to_vec();
        let width = self.bounds.iter().map(|b| b.upper - b.lower).collect::<Vec<_>>();

        if n == 0
            || x.len() != n
            || self.evaluations == 0
            || !self.tolerance.is_finite()
            || self.tolerance <= 0.
            || (0..n).any(|i| {
                width[i] <= 0.
                    || !width[i].is_finite()
                    || !(self.bounds[i].lower..=self.bounds[i].upper).contains(&x[i])
            })
        {
            return Err(Failure::InvalidSettings);
        }

        if rows < n {
            return Err(Failure::Insufficient);
        }

        let mut current = System::new(n)?;
        let mut trial = System::new(n)?;
        let mut active = vec![Active::Interior; n];
        let mut blocked = vec![false; n];
        let mut derivatives = vec![0.; n];
        let mut candidate = vec![0.; n];
        let mut step = vec![0.; n];

        let mut evaluate = |point: &[f64], system: &mut System| {
            if *evaluations >= self.evaluations {
                return Err(Failure::Budget(*evaluations));
            }

            *evaluations += 1;

            system.reset();

            let mut correction = 0.;

            for i in 0..rows {
                derivatives.fill(f64::NAN);

                let r = residual(point, i, &mut derivatives)?;

                let increment = check(r * r)? - correction;
                let next = check(system.loss + increment)?;

                correction = (next - system.loss) - increment;
                system.loss = next;

                for (a, w) in derivatives.iter_mut().zip(&width) {
                    *a = check(*a * w)?;
                }

                system.append(&mut derivatives, -r)?;
            }

            Ok(())
        };

        evaluate(&x, &mut current)?;

        let mut lambda = 1e-3_f64;

        loop {
            let mut projected_gradient = 0.0_f64;

            for j in 0..n {
                active[j] = if x[j] == self.bounds[j].lower {
                    Active::Lower
                } else if x[j] == self.bounds[j].upper {
                    Active::Upper
                } else {
                    Active::Interior
                };

                let g = -(0..=j).map(|i| current.r[i * n + j] * current.rhs[i]).sum::<f64>();

                blocked[j] = active[j] == Active::Lower && g > 0. || active[j] == Active::Upper && g < 0.;

                if !blocked[j] {
                    projected_gradient = projected_gradient.max(check(g.abs())?);
                }
            }

            let scale = current.r.iter().map(|x| x.abs()).fold(0., f64::max);

            if projected_gradient <= self.tolerance {
                if (0..n).any(|i| current.r[i * n + i].abs() <= scale * (rows as f64) * f64::EPSILON) {
                    return Err(Failure::NonIdentifiable);
                }

                let interior = active.iter().all(|a| *a == Active::Interior);

                let Information { condition, inverse_information } =
                    current.information(&width, interior, &mut step)?;

                if condition * rows as f64 * f64::EPSILON >= 1. {
                    return Err(Failure::NonIdentifiable);
                }

                return Ok(Solution {
                    condition,
                    parameters: x,
                    active,
                    evaluations: *evaluations,
                    sum_squares: current.loss,
                    projected_gradient,
                    inverse_information,
                });
            }

            current.step(&mut trial, &blocked, check(scale * lambda)?, &mut step)?;

            if step.iter().any(|s| !s.is_finite()) {
                return Err(Failure::NonFinite);
            }

            for i in 0..n {
                let b = self.bounds[i];

                candidate[i] = (x[i] + width[i] * step[i]).clamp(b.lower, b.upper);
            }

            if candidate == x {
                return Err(Failure::Resolution);
            }

            evaluate(&candidate, &mut trial)?;

            if trial.loss < current.loss {
                std::mem::swap(&mut x, &mut candidate);
                std::mem::swap(&mut current, &mut trial);
                lambda = (lambda * 0.25).max(1e-12);
            } else {
                lambda *= 4.;
            }
        }
    }
}
