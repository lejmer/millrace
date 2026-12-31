//! Sequential comparison of a predeclared candidate set. Use the same
//! innovations across candidates and independent halves within each loss.
//! Repeated-look margins are stopping diagnostics, not confidence levels.
use super::{Design, Estimate, Failure, Moments, finite};
use millrace_stochastic::Stream;

#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub first: u64,
    pub maximum: u64,
    pub verification: u64,
    pub width: f64,
    pub errors: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Fit {
    pub winner: usize,
    pub training: Estimate,
    pub units: u64,
    pub verification: Estimate,
    pub verification_units: u64,
    pub evaluations: u64,
    pub resolved: bool,
}

fn push(m: &mut Moments, n: u64, x: f64) -> Result<(), Failure> {
    m.push(n as f64, x).map_err(|_| Failure::NonFinite)
}

impl Budget {
    /// Each evaluation fills the complete vector of weighted residuals.
    /// The caller can price a whole surface with one path. For independent
    /// replicates A and B, E[A dot B] is the squared norm of the mean.
    pub fn fit(
        self,
        design: Design,
        candidates: usize,
        rows: usize,
        mut evaluate: impl FnMut(usize, Stream, u64, &mut [f64]) -> Result<(), Failure>,
    ) -> Result<Fit, Failure> {
        if candidates < 2
            || rows == 0
            || !(2..=1 << 53).contains(&self.maximum)
            || !(2..=self.maximum).contains(&self.first)
            || !(2..=1 << 53).contains(&self.verification)
            || self.width <= 0.
            || !self.width.is_finite()
            || self.errors <= 0.
            || !self.errors.is_finite()
        {
            return Err(Failure::InvalidSettings);
        }

        // Counts enter the moment update as binary64. Each complete
        // unit needs two distinct addresses, and every candidate is scored.
        let pairs = candidates.checked_mul(candidates - 1).ok_or(Failure::InvalidSettings)? / 2;
        let mut differences = Vec::new();

        differences.try_reserve_exact(pairs).map_err(|_| Failure::InvalidSettings)?;
        differences.resize(pairs, Moments::default());

        let mut a = Vec::new();

        a.try_reserve_exact(rows).map_err(|_| Failure::InvalidSettings)?;
        a.resize(rows, 0.);

        let mut b = vec![0.; rows];
        let mut values = vec![0.; candidates];
        let mut stats = vec![Moments::default(); candidates];

        let mut loss = |candidate, stream: Stream, i: u64| {
            a.fill(f64::NAN);
            b.fill(f64::NAN);
            evaluate(candidate, stream, 2 * i, &mut a)?;
            evaluate(candidate, stream, 2 * i + 1, &mut b)?;

            finite(a.iter().zip(&b).map(|(x, y)| x * y).sum())
        };

        let mut completed = 0;
        let mut target = self.first;
        let stream = design.stream();
        let difference = |i: usize, j: usize| i * (i - 1) / 2 + j;

        let (winner, separated) = loop {
            for i in completed..target {
                for k in 0..candidates {
                    values[k] = loss(k, stream, i)?;
                    push(&mut stats[k], i + 1, values[k])?;

                    for j in 0..k {
                        push(&mut differences[difference(k, j)], i + 1, values[k] - values[j])?;
                    }
                }
            }

            completed = target;

            let best = (0..candidates)
                .min_by(|&i, &j| {
                    stats[i]
                        .finish(target as f64)
                        .mean
                        .total_cmp(&stats[j].finish(target as f64).mean)
                })
                .unwrap();

            let separated = (0..candidates).all(|j| {
                if j == best {
                    return true;
                }

                let delta = differences[difference(j.max(best), j.min(best))].finish(target as f64);

                let gap = if j > best {
                    delta.mean
                } else {
                    -delta.mean
                };

                gap > self.errors * delta.standard_error
            });

            if separated || target == self.maximum {
                break (best, separated);
            }

            target = (target * 2).min(self.maximum);
        };

        let fresh = Stream::occurrence(design.root, u64::from_le_bytes(*b"validate"), design.key, false);
        let mut validation = Moments::default();
        let mut gaps = vec![Moments::default(); candidates];

        for i in 0..self.verification {
            let reference = loss(winner, fresh, i)?;

            push(&mut validation, i + 1, reference)?;

            for (j, m) in gaps.iter_mut().enumerate() {
                if j != winner {
                    push(m, i + 1, loss(j, fresh, i)? - reference)?;
                }
            }
        }

        let confirmed = gaps.iter().enumerate().all(|(j, m)| {
            let gap = m.finish(self.verification as f64);

            j == winner || gap.mean > self.errors * gap.standard_error
        });

        let verification = validation.finish(self.verification as f64);

        Ok(Fit {
            winner,
            training: stats[winner].finish(completed as f64),
            units: completed,
            verification,
            verification_units: self.verification,
            evaluations: (2 * (completed + self.verification))
                .checked_mul(candidates as u64)
                .ok_or(Failure::InvalidSettings)?,
            resolved: separated && confirmed && self.errors * verification.standard_error <= self.width,
        })
    }
}
