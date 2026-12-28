//! Cross-sectional validation on a single authorized chain. Each start is
//! ranked solely by training loss, before any withheld prices are scored.
use super::{Alternative, Calibration, Event, Purpose, Rejection, Residual, Surface};
use millrace_base::Cancellation;
use millrace_numerics::statistics::{
    Failure,
    nonlinear::{Bounds, Fit, Rejected, Settings},
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub struct Search<const N: usize> {
    pub settings: Settings<N>,
    pub starts: [[f64; N]; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct Design {
    pub event: Event,
    pub control: Search<1>,
    pub regime: Search<2>,
    pub jump: Search<2>,
}

impl Design {
    /// Annualized volatilities. Separate the volatility regimes and keep
    /// the compensated downside jump strictly smaller than the asset.
    pub fn european(event: Event) -> Self {
        let limits = |lower, upper| Bounds { lower, upper };
        let base = limits(0.01, 0.32);
        let tolerance = 1e-6;
        let evaluations = 128;

        Self {
            event,
            control: Search {
                settings: Settings {
                    bounds: [limits(0.01, 1.5)],
                    tolerance,
                    evaluations,
                },
                starts: [[0.20], [0.08], [0.60]],
            },
            regime: Search {
                settings: Settings {
                    bounds: [base, limits(0.33, 1.5)],
                    tolerance,
                    evaluations,
                },
                starts: [[0.20, 0.5], [0.08, 0.36], [0.30, 1.0]],
            },
            jump: Search {
                settings: Settings {
                    bounds: [limits(0.01, 1.5), limits(0.001, 0.80)],
                    tolerance,
                    evaluations,
                },
                starts: [[0.20, 0.20], [0.08, 0.05], [0.35, 0.50]],
            },
        }
    }
}

#[derive(Debug)]
pub struct Trial<const N: usize> {
    pub initial: [f64; N],
    pub outcome: Result<Fit<N>, Rejected>,
}

#[derive(Debug)]
pub struct Evaluation<const N: usize> {
    pub trials: Vec<Trial<N>>,
    /// None means every start failed. Never replace such a fit with a guess.
    pub best: Option<Calibration<N>>,
    pub validation: Vec<Residual>,
}

#[derive(Debug)]
pub struct Comparison {
    pub design: Design,
    pub control: Evaluation<1>,
    pub regime: Evaluation<2>,
    pub jump: Evaluation<2>,
}

fn search<const N: usize>(
    spec: Search<N>,
    mut fit: impl FnMut([f64; N], Settings<N>) -> Result<Calibration<N>, Rejection>,
) -> Result<Evaluation<N>, Rejection> {
    let mut best: Option<Calibration<N>> = None;
    let mut trials = Vec::with_capacity(spec.starts.len());

    for initial in spec.starts {
        let outcome = match fit(initial, spec.settings) {
            Ok(calibration) => {
                let diagnostics = calibration.fit.clone();

                if best.as_ref().is_none_or(|b| diagnostics.sum_squares < b.fit.sum_squares) {
                    best = Some(calibration);
                }

                Ok(diagnostics)
            }
            Err(Rejection::Solver(e)) if e.failure != Failure::Cancelled => Err(e),
            Err(other) => return Err(other),
        };

        trials.push(Trial { initial, outcome });
    }

    Ok(Evaluation { trials, best, validation: Vec::new() })
}

impl<const N: usize> Evaluation<N> {
    fn validate(&mut self, withheld: &Surface, stop: &dyn Cancellation) -> Result<(), Rejection> {
        if let Some(best) = &self.best {
            self.validation = withheld
                .score_with(best.law, best.fit.inverse_information.as_ref(), stop)
                .map_err(Rejection::Score)?;
        }

        Ok(())
    }
}

impl Surface {
    /// Sequence keys refer to the synchronized economic timestamp. A
    /// correction cannot move an instrument from validation into fitting.
    pub fn split(mut self, sequences: &[u64], stop: &dyn Cancellation) -> Result<(Self, Self), Rejection> {
        if self.identity.sample.purpose != Purpose::Training || !self.identity.withheld.is_empty() {
            return Err(Rejection::Protected);
        }

        if sequences.is_empty() || sequences.len() >= self.quotes.len() {
            return Err(Rejection::Incompatible);
        }

        if stop.cancelled() {
            return Err(Rejection::Score(Failure::Cancelled));
        }

        let mut keys = sequences.to_vec();

        keys.sort_unstable();

        let mut reserved = Vec::with_capacity(keys.len());
        let mut next = 0;

        self.quotes.retain(|q| {
            if keys.get(next) == Some(&q.fact.key.sequence) {
                reserved.push(*q);
                next += 1;

                return false;
            }

            true
        });

        if stop.cancelled() {
            return Err(Rejection::Score(Failure::Cancelled));
        }

        if next != keys.len() {
            return Err(Rejection::Incompatible);
        }

        Arc::make_mut(&mut self.identity).withheld = keys.into();

        let mut identity = self.identity.as_ref().clone();

        identity.sample.purpose = Purpose::Validation;

        let validation = Self { identity: identity.into(), quotes: reserved };

        Ok((self, validation))
    }

    pub fn compare(self, sequences: &[u64], design: Design, stop: &dyn Cancellation) -> Result<Comparison, Rejection> {
        let (training, validation) = self.split(sequences, stop)?;

        let mut control = search(design.control, |x, s| training.diffusion(x[0], s, stop))?;

        let mut regime = search(design.regime, |x, s| {
            training.alternative(Alternative::Regime(design.event), x, s, stop)
        })?;

        let mut jump = search(design.jump, |x, s| {
            training.alternative(Alternative::Jump(design.event), x, s, stop)
        })?;

        control.validate(&validation, stop)?;
        regime.validate(&validation, stop)?;
        jump.validate(&validation, stop)?;

        Ok(Comparison { design, control, regime, jump })
    }
}
