//! A canonical forest with roots [0,1), [1,2), [2,4), ... in economic ticks.
//! Every split conditions on its parent. Query order and the run horizon do not select a path.
use millrace_symbols::dynamics::{Coupling, Driver, Realisation};
use rand_distr::{Beta, Binomial, Distribution, Gamma};

use crate::{Address, RandomError, Stream};

#[derive(Clone, Copy, Debug)]
pub enum Increment {
    Brownian,
    Count {
        intensity: f64,
    },
    Gamma {
        activity: f64,
        scale: f64,
    },
}

#[derive(Clone, Copy)]
pub struct Path {
    stream: Stream,
    coupling: Coupling,
    hz: u64,
}

impl Path {
    pub fn new(driver: &Driver, root: Realisation, hz: u64) -> Result<Self, RandomError> {
        crate::validate(driver)?;

        if hz == 0 || matches!(driver.law, millrace_symbols::dynamics::Law::Unresolved) {
            return Err(RandomError::Unresolved);
        }

        Ok(Self {
            stream: Stream::new(driver, root),
            coupling: driver.coupling,
            hz,
        })
    }

    /// Independent coordinates for marked jump bins, stable under bin permutation.
    pub fn component(self, key: u64) -> Self {
        Self { stream: self.stream.component(key), ..self }
    }

    pub fn increment(self, kind: Increment, start: u64, end: u64) -> Result<f64, RandomError> {
        if start > end
            || end > i64::MAX as u64
            || !matches!(kind, Increment::Brownian) && matches!(self.coupling, Coupling::Gaussian { .. })
        {
            return Err(RandomError::Incompatible);
        }

        let mut cursor = start;
        let mut total = 0.0;

        while cursor < end {
            let mut left = if cursor == 0 {
                0
            } else {
                1 << (63 - cursor.leading_zeros())
            };

            let mut len = left.max(1);

            // Large absolute dates must not force a one-tick request to
            // sample an inexact root count. Split the canonical root into
            // independent aligned roots, regardless of the queried interval.
            if let Increment::Count { intensity } = kind {
                while len > 1 && intensity * (len as f64 / self.hz as f64) > crate::count::EXACT {
                    len /= 2;
                }

                left = cursor & !(len - 1);
            }

            let duration = len as f64 / self.hz as f64;
            let address = Address { occurrence: left, purpose: len };

            let parent = match kind {
                Increment::Brownian => self.stream.gaussian(6, address, self.coupling) * duration.sqrt(),
                Increment::Count { intensity } => {
                    crate::count::draw(intensity * duration, &mut self.stream.generator(7, address))?
                }
                Increment::Gamma { activity, scale } => Gamma::new(activity * duration, scale)
                    .map_err(|_| RandomError::InvalidLaw)?
                    .sample(&mut self.stream.generator(8, address)),
            };

            let part = self.part(kind, left, len, parent, cursor, end.min(left + len))?;

            if matches!(kind, Increment::Count { .. }) && part > crate::count::EXACT - total {
                return Err(RandomError::NonFinite);
            }

            total += part;
            cursor = left + len;
        }

        total.is_finite().then_some(total).ok_or(RandomError::NonFinite)
    }

    fn part(self, kind: Increment, left: u64, len: u64, parent: f64, start: u64, end: u64) -> Result<f64, RandomError> {
        if start == left && end == left + len {
            return Ok(parent);
        }

        let mid = left + len / 2;
        let h = len as f64 / self.hz as f64;
        let address = Address { occurrence: left, purpose: len };

        let first = match kind {
            Increment::Brownian => 0.5 * (parent + h.sqrt() * self.stream.gaussian(9, address, self.coupling)),
            Increment::Count { .. } => Binomial::new(parent as u64, 0.5)
                .map_err(|_| RandomError::InvalidLaw)?
                .sample(&mut self.stream.generator(10, address)) as f64,
            Increment::Gamma { activity, .. } => {
                let shape = 0.5 * activity * h;

                parent
                    * Beta::new(shape, shape)
                        .map_err(|_| RandomError::InvalidLaw)?
                        .sample(&mut self.stream.generator(11, address))
            }
        };

        let mut result = 0.0;

        if start < mid {
            result = self.part(kind, left, len / 2, first, start, end.min(mid))?;
        }

        if end > mid {
            result += self.part(kind, mid, len / 2, parent - first, start.max(mid), end)?;
        }

        Ok(result)
    }
}
