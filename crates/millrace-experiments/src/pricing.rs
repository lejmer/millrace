//! Paired terminal European controls. One independent unit is a
//! two-world draw. Reductions and checkpoints have constant size.
use crate::dynamics::{Estimate, Moments};
use millrace_diagnostics::dynamics::{Failure, Fault};
use millrace_numerics::statistics::pricing::{Contract, Distribution, Law, Market};
use millrace_stochastic::{Address, Stream};
use millrace_symbols::dynamics::Realisation;

#[derive(Clone, Copy, Debug)]
pub enum Coupling {
    /// Same event threshold and terminal innovation in each law.
    Common,
    Independent {
        group: u64,
    },
}

#[derive(Clone, Copy, Debug)]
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
}

#[derive(Clone, Copy)]
pub struct Run {
    experiment: Experiment,
    baseline: Distribution,
    alternative: Distribution,
    analytic: [f64; 2],
    stats: [Moments; 3],
    completed: u64,
}

impl Experiment {
    pub fn prepare(self) -> Result<Run, Failure> {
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

        let (alternative, b) = price(self.alternative)?;

        Ok(Run {
            experiment: self,
            baseline,
            alternative,
            analytic: [a, b],
            stats: Default::default(),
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

        Ok(Pair {
            index,
            baseline: self.baseline.payoff(u, z).map_err(|_| Fault::Numerical)?,
            alternative: self.alternative.payoff(v, w).map_err(|_| Fault::Numerical)?,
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
        })
    }
}
