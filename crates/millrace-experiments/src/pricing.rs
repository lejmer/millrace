//! Paired terminal European controls. One independent unit is a
//! two-world draw. Reductions and checkpoints have constant size.
mod checkpoint;

use crate::dynamics::{Estimate, Moments};
use millrace_diagnostics::dynamics::{Failure, Fault};
use millrace_numerics::statistics::pricing::{Contract, DiscountRisk, Distribution, Law, Market};
use millrace_stochastic::{Address, Stream};
use millrace_symbols::dynamics::Realisation;

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub enum Coupling {
    /// Same event threshold and terminal innovation in each law.
    Common,
    Independent {
        group: u64,
    },
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Experiment {
    pub market: Market,
    pub contract: Contract,
    pub baseline: Law,
    pub alternative: Law,
    pub root: Realisation,
    pub key: u64,
    pub coupling: Coupling,
    pub samples: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Pair {
    pub index: u64,
    pub baseline: f64,
    pub alternative: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Report {
    pub experiment: Experiment,
    pub baseline: Estimate,
    pub alternative: Estimate,
    pub difference: Estimate,
    pub analytic: [f64; 2],
    pub rate_volatility: f64,
}

#[derive(Clone, Copy)]
pub struct Run {
    experiment: Experiment,
    baseline: Distribution,
    alternative: Distribution,
    analytic: [f64; 2],
    stats: [Moments; 3],
    rate_volatility: f64,
    rate: DiscountRisk,
    completed: u64,
}

impl Experiment {
    pub fn prepare(self) -> Result<Run, Failure> {
        self.prepare_with_rates(0.)
    }

    /// Replace the alternative's fixed forward path with an independent
    /// short-rate innovation, holding the initial discount curve fixed.
    pub fn prepare_with_rates(self, rate_volatility: f64) -> Result<Run, Failure> {
        let rate = DiscountRisk::ho_lee(self.contract.years, rate_volatility).map_err(|_| Fault::Incompatible)?;

        if !(2..=1 << 53).contains(&self.samples) {
            return Err(Fault::Exhausted.into());
        }

        if matches!(self.coupling,Coupling::Independent{group} if group==self.root.group) {
            return Err(Fault::Incompatible.into());
        }

        let price = |law| {
            let distribution = self.market.distribution(self.contract, law).map_err(|_| Fault::Incompatible)?;
            let exact = distribution.analytic().map_err(|_| Fault::Numerical)?.price;

            Ok::<_, Failure>((distribution, exact))
        };

        let (baseline, a) = price(self.baseline)?;

        let alternative = self
            .market
            .distribution(self.contract, self.alternative)
            .map_err(|_| Fault::Incompatible)?;

        let b = rate.analytic(alternative).map_err(|_| Fault::Numerical)?.price;

        Ok(Run {
            experiment: self,
            baseline,
            alternative,
            analytic: [a, b],
            stats: Default::default(),
            rate,
            rate_volatility,
            completed: 0,
        })
    }
}

impl Run {
    pub fn completed(&self) -> u64 {
        self.completed
    }

    /// Reconstruct one pair without advancing or retaining a path.
    pub fn pair(&self, index: u64) -> Result<Pair, Failure> {
        let spec = self.experiment;

        if index >= spec.samples {
            return Err(Fault::Exhausted.into());
        }

        let draw = |root| {
            let stream = Stream::occurrence(root, u64::from_le_bytes(*b"eurocall"), spec.key, false);
            let address = Address { occurrence: index, purpose: 0 };

            (stream.open(address), stream.normal(address))
        };

        let (u, z) = draw(spec.root);

        let (v, w) = match spec.coupling {
            Coupling::Common => (u, z),
            Coupling::Independent { group } => draw(Realisation { group, ..spec.root }),
        };

        let alternative = if self.rate_volatility == 0. {
            self.alternative.payoff(v, w)
        } else {
            let stream = Stream::occurrence(spec.root, u64::from_le_bytes(*b"ratepath"), spec.key, false);
            let shock = stream.normal(Address { occurrence: index, purpose: 0 });

            self.rate.payoff(self.alternative, v, w, shock)
        }
        .map_err(|_| Fault::Numerical)?;

        Ok(Pair {
            index,
            baseline: self.baseline.payoff(u, z).map_err(|_| Fault::Numerical)?,
            alternative,
        })
    }

    /// Advance atomically. A copy of Run is a complete in-memory checkpoint.
    pub fn advance(&mut self, until: u64, stop: &dyn Fn() -> bool) -> Result<(), Failure> {
        if until > self.experiment.samples || until < self.completed {
            return Err(Fault::Exhausted.into());
        }

        let mut stats = self.stats;

        for index in self.completed..until {
            if stop() {
                return Err(Fault::Cancellation.into());
            }

            let pair = self.pair(index)?;
            let n = (index + 1) as f64;

            stats[0].push(n, pair.baseline)?;
            stats[1].push(n, pair.alternative)?;
            stats[2].push(n, pair.alternative - pair.baseline)?;
        }

        self.stats = stats;
        self.completed = until;

        Ok(())
    }

    pub fn finish(self) -> Result<Report, Failure> {
        if self.completed != self.experiment.samples {
            return Err(Fault::Unresolved.into());
        }

        let [baseline, alternative, difference] = self.stats.map(|s| s.finish(self.completed as f64));

        Ok(Report {
            experiment: self.experiment,
            baseline,
            alternative,
            difference,
            analytic: self.analytic,
            rate_volatility: self.rate_volatility,
        })
    }
}
