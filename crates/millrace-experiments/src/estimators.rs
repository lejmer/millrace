//! Randomisation units, variance reduction and shared maturity simulation.
//! Each callback sees explicit addresses and can reject a failed evaluation.
use crate::dynamics::{Estimate, Moments};
use millrace_numerics::statistics::Failure;
pub use millrace_stochastic::{Address, Stream};
use millrace_symbols::dynamics::Realisation;

pub mod calibration;
pub mod surface;

#[derive(Clone, Copy, Debug)]
pub struct Design {
    pub root: Realisation,
    pub key: u64,
}

impl Design {
    pub fn stream(self) -> Stream {
        Stream::occurrence(self.root, u64::from_le_bytes(*b"estimate"), self.key, false)
    }
}

#[derive(Clone, Copy)]
pub enum Rule<'a> {
    Independent,
    Antithetic,
    /// Equal-probability strata on coordinate zero. One sample per
    /// stratum within each independent replication.
    Stratified(usize),
    /// Rank-one lattice with one independent random shift per coordinate
    /// and replicate. Odd generators give full cycles modulo 2^m.
    Lattice {
        points: usize,
        generators: &'a [u64],
    },
}

#[derive(Clone, Copy)]
pub struct Observation {
    pub response: f64,
    pub density_ratio: f64,
    /// Zero-mean under the target law, with coefficient fixed independently.
    pub centered_control: f64,
}

impl Observation {
    pub fn plain(response: f64) -> Self {
        Self { response, density_ratio: 1., centered_control: 0. }
    }

    fn adjusted(self, beta: f64) -> Result<f64, Failure> {
        if self.density_ratio < 0. {
            return Err(Failure::InvalidSettings);
        }

        finite((self.response - beta * self.centered_control) * self.density_ratio)
    }
}

fn finite(x: f64) -> Result<f64, Failure> {
    if x.is_finite() {
        Ok(x)
    } else {
        Err(Failure::NonFinite)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Sampling {
    pub estimate: Estimate,
    pub independent_units: u64,
    pub evaluations: u64,
}

impl Design {
    /// Conditional means and likelihood-ratio scores are ordinary
    /// responses. Uncertainty is measured across independent units only.
    pub fn estimate(
        self,
        units: u64,
        rule: Rule<'_>,
        beta: f64,
        scratch: &mut [f64],
        mut response: impl FnMut(&[f64]) -> Result<Observation, Failure>,
    ) -> Result<Sampling, Failure> {
        if !(2..=1 << 53).contains(&units) || scratch.is_empty() || !beta.is_finite() {
            return Err(Failure::InvalidSettings);
        }

        let points = match rule {
            Rule::Independent => 1,
            Rule::Antithetic => 2,
            Rule::Stratified(n) if (2..=1 << 24).contains(&n) => n,
            Rule::Lattice { points, generators }
                if (2..=1 << 24).contains(&points)
                    && points.is_power_of_two()
                    && generators.len() == scratch.len()
                    && generators.iter().all(|g| g % 2 == 1) =>
            {
                points
            }
            _ => return Err(Failure::InvalidSettings),
        };

        let evaluations = units.checked_mul(points as u64).ok_or(Failure::InvalidSettings)?;
        let stream = self.stream();
        let mut moments = Moments::default();

        for unit in 0..units {
            let mut average = 0.;

            for i in 0..points {
                for (j, u) in scratch.iter_mut().enumerate() {
                    let occurrence = match rule {
                        Rule::Stratified(_) => unit * points as u64 + i as u64,
                        _ => unit,
                    };

                    let draw = || stream.open(Address { occurrence, purpose: j as u64 });

                    *u = match rule {
                        Rule::Antithetic if i == 1 => 1. - *u,
                        Rule::Stratified(n) if j == 0 => (i as f64 + draw()) / n as f64,
                        Rule::Lattice { generators, .. } => {
                            // Store the previous point in the caller's scratch.
                            // A power-of-two grid gives an exact cyclic shift.
                            if i == 0 {
                                ((draw() * 4503599627370496.).floor() + 0.5) / 4503599627370496.
                            } else {
                                let stride = (generators[j] % points as u64) as f64 / points as f64;

                                if *u >= 1. - stride {
                                    *u - (1. - stride)
                                } else {
                                    *u + stride
                                }
                            }
                        }
                        _ => draw(),
                    };

                    if *u <= 0. || *u >= 1. {
                        return Err(Failure::Resolution);
                    }
                }

                average = finite(average + (response(scratch)?.adjusted(beta)? - average) / (i + 1) as f64)?;
            }

            moments.push((unit + 1) as f64, average).map_err(|_| Failure::NonFinite)?;
        }

        Ok(Sampling {
            estimate: moments.finish(units as f64),
            independent_units: units,
            evaluations,
        })
    }

    /// The callback supplies a fine sample and its coupled coarse sample.
    /// Level zero has no coarse leg. Levels use independent streams.
    pub fn multilevel(
        self,
        counts: &[u64],
        mut sample: impl FnMut(usize, u64, Stream) -> Result<(f64, Option<f64>), Failure>,
    ) -> Result<Estimate, Failure> {
        if counts.is_empty() || counts.iter().any(|n| !(2..=1 << 53).contains(n)) {
            return Err(Failure::InvalidSettings);
        }

        let mut mean = 0.;
        let mut variance = 0.;

        for (level, &n) in counts.iter().enumerate() {
            let stream = Stream::occurrence(
                self.root,
                u64::from_le_bytes(*b"multilev"),
                self.key.checked_add(level as u64).ok_or(Failure::InvalidSettings)?,
                false,
            );

            let mut stats = Moments::default();

            for i in 0..n {
                let (fine, coarse) = sample(level, i, stream)?;

                if coarse.is_some() != (level != 0) {
                    return Err(Failure::InvalidSettings);
                }

                stats
                    .push((i + 1) as f64, fine - coarse.unwrap_or(0.))
                    .map_err(|_| Failure::NonFinite)?;
            }

            let result = stats.finish(n as f64);

            mean = finite(mean + result.mean)?;
            variance = finite(variance + result.standard_error.powi(2))?;
        }

        Ok(Estimate { mean, standard_error: variance.sqrt() })
    }
}
