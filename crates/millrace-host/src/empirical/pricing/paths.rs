//! Reduce one pair of laws at a time. Never retain simulated paths.
//! The caller owns checkpoint publication and the source revision.
use super::Valuation;
use millrace::pricing::Estimate;
use millrace::{
    Evaluator, Repeated,
    calibration::authored::Inputs,
    pricing::{Pair, Reduction, Run, innovations},
};
use millrace_base::Cancellation;
use millrace_diagnostics::dynamics::Fault;
use millrace_numerics::statistics::Failure;
use millrace_numerics::statistics::pricing::DiscountRisk;
use millrace_symbols::dynamics::Realisation;
use sha2::{Digest, Sha256};

pub struct Report {
    /// Matched residuals in price units. Sampling error is diagnostic,
    /// never a deterministic bound or a proof of law equality.
    pub discrepancies: [f64; 3],
    pub sampled_control: bool,
    pub analytic: [f64; 2],
    pub baseline: Estimate,
    pub alternative: Estimate,
    pub difference: Estimate,
}

struct Payoff<'a> {
    amount: Repeated<'a>,
    density: Repeated<'a>,
    discount: Repeated<'a>,
}

impl<'a> Payoff<'a> {
    fn new(model: &'a millrace::calibration::authored::Model) -> Result<Self, Fault> {
        Ok(Self {
            amount: Repeated::new(&model.realization, 3).map_err(|_| Fault::Incompatible)?,
            density: Repeated::new(&model.density, 3).map_err(|_| Fault::Incompatible)?,
            discount: Repeated::new(&model.discount, 3).map_err(|_| Fault::Incompatible)?,
        })
    }

    fn bind(&mut self, input: &Inputs) -> Result<(), Fault> {
        for operation in [&mut self.amount, &mut self.density, &mut self.discount] {
            operation.bind(input.coordinates()).map_err(|_| Fault::Incompatible)?;
        }

        Ok(())
    }

    fn price(&mut self, coordinates: &[f64]) -> Result<f64, Fault> {
        let density = self.density.value(coordinates).map_err(|_| Fault::Numerical)?;
        let discount = self.discount.value(coordinates).map_err(|_| Fault::Numerical)?;
        let amount = self.amount.value(coordinates).map_err(|_| Fault::Numerical)?;
        let value = amount * discount * density;

        if density < 0. || discount <= 0. || !value.is_finite() {
            return Err(Fault::Numerical);
        }

        Ok(value)
    }
}

pub struct Simulation {
    pub sequence: u64,
    pub family: String,
    pub rate: f64,
    pub report: Report,
}

pub struct Paths {
    pub samples: u64,
    pub seed: u64,
    /// When present, isolate the short-rate effect for each fitted law.
    pub rate_volatility: Option<f64>,
}

impl Valuation {
    pub fn simulate(&self, samples: u64, seed: u64, stop: &dyn Cancellation) -> Result<Vec<Simulation>, Failure> {
        Paths { samples, seed, rate_volatility: None }
            .run(self, [0; 32], None, None, stop)
            .map(|p| p.0)
            .map_err(|fault| match fault {
                Fault::Cancellation => Failure::Cancelled,
                Fault::Incompatible | Fault::Exhausted => Failure::InvalidSettings,
                _ => Failure::NonFinite,
            })
    }
}

impl Paths {
    pub fn run(
        &self,
        valuation: &Valuation,
        sources: [u8; 32],
        resume: Option<&[u8]>,
        pause: Option<u64>,
        stop: &dyn Cancellation,
    ) -> Result<(Vec<Simulation>, Vec<u8>), Fault> {
        if !(2..=1 << 53).contains(&self.samples)
            || pause.is_some_and(|n| n == 0 || n >= self.samples)
            || self.rate_volatility.is_some_and(|v| !v.is_finite() || v < 0.)
        {
            return Err(Fault::Incompatible);
        }

        let mut digest = Sha256::new()
            .chain_update(b"millrace.valuation")
            .chain_update(sources)
            .chain_update(valuation.snapshot)
            .chain_update(valuation.policy)
            .chain_update(valuation.cutoff.tick.to_le_bytes())
            .chain_update(valuation.cutoff.batch.to_le_bytes())
            .chain_update([u8::from(self.rate_volatility.is_some())]);

        if let Some(curve) = &valuation.curve {
            digest.update(curve.fingerprint);
            digest.update(curve.sample().policy);
        }

        let c = &valuation.comparison;
        let mut remaining = resume.unwrap_or_default();
        let mut results = Vec::new();
        let mut checkpoint = Vec::new();
        let mut cursor = None;

        digest.update(self.samples.to_le_bytes());
        digest.update(self.seed.to_le_bytes());
        digest.update(self.rate_volatility.unwrap_or_default().to_le_bytes());

        for (i, current) in c.models.iter().enumerate() {
            let Some(fit) = current.best() else {
                continue;
            };

            let baseline = if self.rate_volatility.is_some() || c.models.len() == 1 {
                current
            } else if i != 0 {
                &c.models[0]
            } else {
                continue;
            };

            let Some(control) = baseline.best() else {
                continue;
            };

            let family = &current.model.name;
            let mut first = Payoff::new(&baseline.model)?;
            let mut second = Payoff::new(&current.model)?;
            let mut exact = Evaluator::new(&current.model.expectation);
            let mut reference = Evaluator::new(&baseline.model.expectation);

            for row in &current.validation {
                let key = row.quote.fact.key.sequence;
                let root = Realisation { seed: self.seed, replicate: 0, group: 0 };

                let deviation =
                    DiscountRisk::ho_lee(row.quote.contract.years, self.rate_volatility.unwrap_or_default())
                        .map_err(|_| Fault::Numerical)?
                        .deviation();

                let a = Inputs::new(&control.parameters, valuation.market, c.event, row.quote, 0.)
                    .map_err(|_| Fault::Incompatible)?;

                let b = Inputs::new(&fit.parameters, valuation.market, c.event, row.quote, deviation)
                    .map_err(|_| Fault::Incompatible)?;

                first.bind(&a)?;
                second.bind(&b)?;

                let analytic = [
                    reference.value(a.coordinates()).map_err(|_| Fault::Numerical)?,
                    exact.value(b.coordinates()).map_err(|_| Fault::Numerical)?,
                ];

                let mut identity = digest.clone().chain_update(key.to_le_bytes()).chain_update(family.as_bytes());

                for x in a.coordinates().iter().chain(b.coordinates()).chain(&analytic) {
                    identity.update(x.to_le_bytes());
                }

                let evidence = identity.finalize().into();
                let mut run = Reduction::default();

                if resume.is_some() {
                    let (saved, tail) = remaining.split_at_checked(Run::CHECKPOINT_BYTES).ok_or(Fault::Checkpoint)?;

                    run.restore(&evidence, saved, self.samples)?;

                    if cursor.replace(run.completed()).is_some_and(|n| n != run.completed()) {
                        return Err(Fault::Checkpoint);
                    }

                    remaining = tail;
                }

                run.advance(pause.unwrap_or(self.samples), &|| stop.cancelled(), |index| {
                    let draws = innovations(root, key, index, deviation != 0.);

                    let baseline = if c.models.len() == 1 && self.rate_volatility.is_none() {
                        analytic[0]
                    } else {
                        first.price(&[draws[0], draws[1], 0.])?
                    };

                    let alternative = second.price(&draws)?;

                    Ok(Pair { index, baseline, alternative })
                })
                .map_err(|e| e.fault)?;

                if pause.is_some() {
                    checkpoint.try_reserve(Run::CHECKPOINT_BYTES).map_err(|_| Fault::Exhausted)?;
                    checkpoint.extend_from_slice(&run.checkpoint(&evidence)?);
                } else {
                    let [baseline, alternative, difference] = run.estimates().map_err(|e| e.fault)?;

                    let discrepancies = [
                        baseline.mean - analytic[0],
                        alternative.mean - analytic[1],
                        difference.mean - (analytic[1] - analytic[0]),
                    ];

                    if discrepancies.iter().any(|v| !v.is_finite()) {
                        return Err(Fault::Numerical);
                    }

                    let report = Report {
                        discrepancies,
                        sampled_control: c.models.len() > 1 || self.rate_volatility.is_some(),
                        analytic,
                        baseline,
                        alternative,
                        difference,
                    };

                    results.push(Simulation {
                        sequence: key,
                        family: family.clone(),
                        rate: row.quote.rate,
                        report,
                    });
                }
            }
        }

        if !remaining.is_empty() || (resume.is_some() && cursor.is_none()) || (pause.is_some() && checkpoint.is_empty())
        {
            return Err(Fault::Checkpoint);
        }

        Ok((results, checkpoint))
    }
}
