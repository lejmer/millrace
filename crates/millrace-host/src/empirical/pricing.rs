//! Bind the written std.pricing terms to a synchronized, authorized
//! surface. The pricing kernels never see source modules or provider paths.
use super::{E, Issue, Time, Training};
use millrace::{
    Data,
    calibration::{Columns, Comparison, Design, Event, Market, Rejection},
    pricing::{Coupling, Experiment, Report},
};
use millrace_base::Cancellation;
use millrace_frontend::Workspace;
use millrace_numerics::{Number, statistics::Failure};
use millrace_symbols::{Type, dynamics::Realisation};

pub struct Valuation {
    pub snapshot: [u8; 32],
    pub policy: [u8; 32],
    pub cutoff: Time,
    pub price: Type,
    pub market: Market,
    pub withheld: Vec<u64>,
    pub comparison: Comparison,
}

fn number(value: &Data) -> Option<f64> {
    let Data::Num(n) = value else {
        return None;
    };

    let Number::Real(x) = n.to_real().ok()? else {
        return None;
    };

    Some(x)
}

impl Training<'_> {
    pub fn calibrate(
        &self,
        workspace: &Workspace,
        module: &str,
        terms: &str,
        stop: &dyn Cancellation,
    ) -> Result<Valuation, Issue> {
        let issue = |kind| Issue::new(self.partition.site, kind);
        let invalid = || issue(E::TypeMismatch);

        // A local replacement under the same module name may rearrange
        // fields of identical type. Only decode the shipped record layout.
        let index = workspace.index(stop).map_err(|_| issue(E::ResourceLimit))?;

        for library in ["std.pricing", "std.finance", "std.time"] {
            let tree = index.tree(library).ok_or_else(invalid)?;

            if !workspace.is_embedded(tree.source().revision().file) {
                return Err(invalid());
            }
        }

        let terms = workspace.evaluate_with_evidence(module, terms)?;

        let (Type::Nominal(name, args), Data::Record(fields)) = (&terms.ty, &terms.value) else {
            return Err(invalid());
        };

        let source = &self.partition.source;

        if name.as_ref() != "std.pricing.EuropeanTerms"
            || source.schema.qualified() != "std.pricing.EuropeanChain"
            || args.as_ref() != source.arguments.as_slice()
            || args.len() != 2
        {
            return Err(invalid());
        }

        let [spot, rate, dividend, delay, probability, Data::List(keys)] = fields.as_ref() else {
            return Err(invalid());
        };

        if !matches!(spot,Data::Num(Number::Ratio(q)) if q.numerator()>0 && q.numerator()<=1i64<<53 && q.denominator()==1)
        {
            return Err(issue(E::Domain));
        }

        let market = Market {
            spot: number(spot).ok_or_else(invalid)?,
            rate: number(rate).ok_or_else(invalid)?,
            yield_rate: number(dividend).ok_or_else(invalid)?,
        };

        let event = Event {
            years: number(delay).ok_or_else(invalid)? / (365. * 86400.),
            probability: number(probability).ok_or_else(invalid)?,
        };

        let mut withheld = keys
            .iter()
            .map(|key| match key {
                Data::Num(Number::Int(v)) => u64::try_from(*v).map_err(|_| issue(E::Domain)),
                _ => Err(invalid()),
            })
            .collect::<Result<Vec<_>, _>>()?;

        withheld.sort_unstable();

        let columns = Columns {
            strike: "strike",
            call: "call",
            expiry: "expiry",
            bid: "bid",
            ask: "ask",
        };

        let surface = self.surface(market, columns, stop)?;
        let identity = surface.identity();
        let price = identity.price.clone();
        let snapshot = identity.fingerprint;

        let comparison = surface.compare(&withheld, Design::european(event), stop).map_err(|e| {
            issue(match e {
                Rejection::Score(Failure::Cancelled) => E::ResourceLimit,
                Rejection::Solver(e) if e.failure == Failure::Cancelled => E::ResourceLimit,
                Rejection::Incompatible | Rejection::Protected => E::Domain,
                _ => E::Solver,
            })
        })?;

        Ok(Valuation {
            snapshot,
            policy: self.sample.policy,
            cutoff: self.sample.known_at,
            price,
            market,
            withheld,
            comparison,
        })
    }
}

pub struct Simulation {
    pub sequence: u64,
    pub family: &'static str,
    pub report: Report,
}

impl Valuation {
    /// Compare each successful alternative with the control. Couple by
    /// instrument, so omitting a failed law never changes any other draw.
    pub fn simulate(&self, samples: u64, seed: u64, stop: &dyn Cancellation) -> Result<Vec<Simulation>, Failure> {
        if !(2..=1 << 53).contains(&samples) {
            return Err(Failure::InvalidSettings);
        }

        let mut results = Vec::new();

        let Some(base) = &self.comparison.control.best else {
            return Ok(results);
        };

        for (family, fit) in [
            ("regime", &self.comparison.regime),
            ("jump", &self.comparison.jump),
        ] {
            let Some(other) = &fit.best else {
                continue;
            };

            for item in &self.comparison.control.validation {
                let key = item.quote.fact.key.sequence;

                let spec = Experiment {
                    market: self.market,
                    contract: item.quote.contract,
                    baseline: base.law,
                    alternative: other.law,
                    root: Realisation { seed, replicate: 0, group: 0 },
                    key,
                    coupling: Coupling::Common,
                    samples,
                };

                let mut run = spec.prepare().map_err(|_| Failure::InvalidSettings)?;

                run.advance(samples, &|| stop.cancelled()).map_err(|e| match e.fault {
                    millrace_diagnostics::dynamics::Fault::Cancellation => Failure::Cancelled,
                    _ => Failure::NonFinite,
                })?;

                let report = run.finish().map_err(|_| Failure::NonFinite)?;

                results.push(Simulation { sequence: key, family, report });
            }
        }

        Ok(results)
    }
}
