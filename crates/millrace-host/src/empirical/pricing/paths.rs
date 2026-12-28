//! Reduce one pair of laws at a time. Never retain simulated paths.
//! The caller owns checkpoint publication and the source revision.
use super::Valuation;
use millrace::pricing::{Coupling, Experiment, Report, Run};
use millrace_base::Cancellation;
use millrace_diagnostics::dynamics::Fault;
use millrace_numerics::statistics::Failure;
use millrace_symbols::dynamics::Realisation;
use sha2::{Digest, Sha256};

pub struct Simulation {
    pub sequence: u64,
    pub family: &'static str,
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

        // A failed alternative cannot shift the draw addresses of any
        // other fit. Each instrument has its own occurrence key.
        for (family, law, validation) in [
            ("diffusion", c.control.best.as_ref().map(|b| b.law), &c.control.validation),
            ("regime", c.regime.best.as_ref().map(|b| b.law), &c.regime.validation),
            ("jump", c.jump.best.as_ref().map(|b| b.law), &c.jump.validation),
        ] {
            let Some(alternative) = law else {
                continue;
            };

            let baseline = if self.rate_volatility.is_some() {
                alternative
            } else if let Some(base) = &c.control.best {
                if family == "diffusion" {
                    continue;
                }

                base.law
            } else {
                continue;
            };

            let evidence = digest.clone().chain_update(family.as_bytes()).finalize().into();

            for row in validation {
                let key = row.quote.fact.key.sequence;

                let spec = Experiment {
                    market: row.quote.market(valuation.market),
                    contract: row.quote.contract,
                    baseline,
                    alternative,
                    root: Realisation { seed: self.seed, replicate: 0, group: 0 },
                    key,
                    coupling: Coupling::Common,
                    samples: self.samples,
                };

                let mut run = spec
                    .prepare_with_rates(self.rate_volatility.unwrap_or_default())
                    .map_err(|e| e.fault)?;

                if resume.is_some() {
                    let (saved, tail) = remaining.split_at_checked(Run::CHECKPOINT_BYTES).ok_or(Fault::Checkpoint)?;

                    run.restore(&evidence, saved)?;

                    if cursor.replace(run.completed()).is_some_and(|n| n != run.completed()) {
                        return Err(Fault::Checkpoint);
                    }

                    remaining = tail;
                }

                run.advance(pause.unwrap_or(self.samples), &|| stop.cancelled())
                    .map_err(|e| e.fault)?;

                if pause.is_some() {
                    checkpoint.try_reserve(Run::CHECKPOINT_BYTES).map_err(|_| Fault::Exhausted)?;
                    checkpoint.extend_from_slice(&run.checkpoint(&evidence)?);
                } else {
                    let report = run.finish().map_err(|e| e.fault)?;

                    results.push(Simulation { sequence: key, family, report });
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
