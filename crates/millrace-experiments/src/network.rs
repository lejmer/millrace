//! Interface equality and empirical response comparisons are separate claims.
use millrace_backend::dynamics::Kernels;
use millrace_diagnostics::dynamics::{Failure, Fault};
use millrace_execution_ir::dynamics::DynamicPlan;
use millrace_runtime::dynamics::{Outcome, Record, Run};
use millrace_stochastic::CustomLaw;
use millrace_symbols::dynamics::Kind;
use std::collections::BTreeMap;

pub struct Pair<'a> {
    pub detailed: &'a DynamicPlan,
    pub candidate: &'a DynamicPlan,
}

impl Pair<'_> {
    pub fn compatible(&self) -> bool {
        matches!((&self.detailed.network,&self.candidate.network),(Some(a),Some(b)) if a.interface==b.interface)
    }
}

/// Sum same-unit quantities at the declared horizon. Each side declares
/// the slots that implement the external observable.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Measure {
    Cash(u32),
    Stock(u32),
    Debt(u32),
    SettledVolume(u32),
}

pub struct Projection<'a> {
    pub unit: Kind,
    pub detailed: &'a [Measure],
    pub candidate: &'a [Measure],
}

impl Measure {
    pub(crate) fn kind(self, p: &DynamicPlan) -> Option<Kind> {
        let instrument = |i: u32| p.market.instruments.get(i as usize).map(|a| Kind::Shares(a.asset));

        match self {
            Self::Cash(i) => Some(Kind::Money(p.accounts.get(i as usize)?.unit)),
            Self::Stock(i) => instrument(p.market.positions.get(i as usize)?.instrument),
            Self::Debt(i) => Some(Kind::Money(p.accounts[p.claims.get(i as usize)?.from as usize].unit)),
            Self::SettledVolume(i) => instrument(p.market.venues.get(i as usize)?.instrument),
        }
    }

    pub(crate) fn observe(self, run: &Run<'_>) -> Result<i128, Fault> {
        Ok(match self {
            Self::Cash(i) => i128::from(run.balances()[i as usize]),
            Self::Stock(i) => i128::from(run.resources().positions[i as usize].units),
            Self::Debt(i) => i128::from(run.exposure(i).ok_or(Fault::Missing)?.2),
            Self::SettledVolume(i) => run
                .market()
                .trades
                .iter()
                .filter(|t| t.venue == i && t.settled.is_some())
                .map(|t| i128::from(t.quantity))
                .sum(),
        })
    }
}

pub struct Study<'a> {
    pub baseline: Pair<'a>,
    pub intervention: Pair<'a>,
    pub observable: Projection<'a>,
    pub horizon: u64,
    pub samples: u64,
    pub tolerance: f64,
    pub alpha: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Discrepancy {
    pub empirical: f64,
    pub lower: f64,
    pub upper: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Evidence {
    pub baseline: Discrepancy,
    pub intervention: Discrepancy,
    pub paired_effect: Discrepancy,
    pub within_tolerance: bool,
}

/// Difference of two empirical CDFs in common integer storage units.
/// Memory is proportional to distinct observed values, never trajectories.
#[derive(Default)]
struct Cdf(BTreeMap<i128, i64>);

impl Cdf {
    fn observe(&mut self, values: [i128; 2]) {
        *self.0.entry(values[0]).or_default() += 1;
        *self.0.entry(values[1]).or_default() -= 1;
    }

    fn finish(self, n: f64, radius: f64) -> Discrepancy {
        let mut delta = 0i64;
        let mut worst = 0;

        for change in self.0.into_values() {
            delta += change;
            worst = worst.max(delta.abs());
        }

        let empirical = worst as f64 / n;

        Discrepancy {
            empirical,
            lower: (empirical - radius).max(0.),
            upper: (empirical + radius).min(1.),
        }
    }
}

impl<'a> Study<'a> {
    /// The caller supplies one reusable kernel adapter for each
    /// plan. Coupling uses common replicate addresses across all four runs.
    pub fn evaluate<K: Kernels>(
        &self,
        laws: &[&dyn CustomLaw],
        mut kernels: impl FnMut(&'a DynamicPlan) -> K,
    ) -> Result<Evidence, Failure> {
        if !self.baseline.compatible() || !self.intervention.compatible() {
            return Err(Fault::Incompatible.into());
        }

        let base = self.baseline.detailed;

        if !(1..=1 << 53).contains(&self.samples)
            || !(0.0..=1.0).contains(&self.tolerance)
            || !(self.alpha > 0. && self.alpha < 1.)
            || self.horizon < base.start
            || self.horizon > i64::MAX as u64
        {
            return Err(Fault::Invariant.into());
        }

        let maps = [self.observable.detailed, self.observable.candidate];

        let plans = [
            [base, self.baseline.candidate],
            [self.intervention.detailed, self.intervention.candidate],
        ];

        for map in maps {
            let mut terms = map.to_vec();

            terms.sort_unstable();

            if terms.windows(2).any(|p| p[0] == p[1]) {
                return Err(Fault::Duplicate.into());
            }
        }

        for pair in plans {
            for (p, map) in pair.into_iter().zip(maps) {
                if p.hz != base.hz || p.start != base.start || p.realisation != base.realisation {
                    return Err(Fault::Incompatible.into());
                }

                if map.is_empty() || map.iter().any(|m| m.kind(p) != Some(self.observable.unit)) {
                    return Err(Fault::Type.into());
                }
            }
        }

        let mut machines = plans.map(|pair| pair.map(&mut kernels));
        let configuration = machines[0][0].configuration();

        if machines.iter().flatten().any(|worker| worker.configuration() != configuration) {
            return Err(Fault::Revision.into());
        }

        let mut control = Cdf::default();
        let mut shock = Cdf::default();
        let mut response = Cdf::default();

        for i in 0..self.samples {
            let mut root = base.realisation;

            root.replicate = root.replicate.checked_add(i).ok_or(Fault::Exhausted)?;

            let mut results = [[0i128; 2]; 2];

            for ((pair, row), adapters) in plans.into_iter().zip(&mut results).zip(&mut machines) {
                for (((p, map), value), adapter) in pair.into_iter().zip(maps).zip(row).zip(adapters) {
                    let mut run = Run::replicate(p, laws, root)?;

                    run.advance(self.horizon, adapter)?;

                    if adapter.configuration() != configuration {
                        return Err(Fault::Revision.into());
                    }

                    run.provider_identity()?;

                    for m in map {
                        *value = value.checked_add(m.observe(&run)?).ok_or(Fault::Numerical)?;
                    }
                }
            }

            control.observe(results[0]);
            shock.observe(results[1]);

            response.observe([
                results[1][0].checked_sub(results[0][0]).ok_or(Fault::Numerical)?,
                results[1][1].checked_sub(results[0][1]).ok_or(Fault::Numerical)?,
            ]);
        }

        // Two-sided DKW, union bound over six CDFs. Dependence inside
        // a replicate is allowed. Independent replicates are required.
        let n = self.samples as f64;
        let radius = 2. * ((12f64.ln() - self.alpha.ln()) / (2. * n)).sqrt();
        let baseline = control.finish(n, radius);
        let intervention = shock.finish(n, radius);
        let paired_effect = response.finish(n, radius);
        let within_tolerance = baseline.upper.max(intervention.upper).max(paired_effect.upper) <= self.tolerance;

        Ok(Evidence {
            baseline,
            intervention,
            paired_effect,
            within_tolerance,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Divergence {
    pub index: usize,
    pub baseline: Option<Record>,
    pub intervention: Option<Record>,
}

/// Compare exact histories under a shared slot layout. The first
/// unequal committed effect is a witness, not a necessity proof.
pub fn first_difference(a: &Run<'_>, b: &Run<'_>) -> Result<Option<Divergence>, Fault> {
    if !a.plan().trace || !b.plan().trace {
        return Err(Fault::Access);
    }

    if a.plan().route_ids != b.plan().route_ids || a.plan().actor_ids != b.plan().actor_ids {
        return Err(Fault::Incompatible);
    }

    let mut left = a.trace().iter();
    let mut right = b.trace().iter();

    for index in 0..left.len().max(right.len()) {
        let baseline = left.next();
        let intervention = right.next();

        let same_market = match baseline.map(|r| r.outcome) {
            Some(Outcome::Market(i)) => a.market().same_event(b.market(), i),
            _ => true,
        };

        if baseline != intervention || !same_market {
            return Ok(Some(Divergence { index, baseline, intervention }));
        }
    }

    Ok(None)
}
