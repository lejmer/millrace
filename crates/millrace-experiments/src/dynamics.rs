//! Streaming controlled comparisons. Never retain all the trajectories of a sweep.
use millrace_diagnostics::dynamics::{Failure, Fault};
use millrace_execution_ir::dynamics::DynamicPlan;
use millrace_runtime::dynamics::Run;
use millrace_stochastic::CustomLaw;
use millrace_symbols::dynamics::Realisation;

pub enum Intervention<'a> {
    /// Same exogenous stream addresses across both worlds.
    Paired(&'a DynamicPlan),
    Independent {
        plan: &'a DynamicPlan,
        group: u64,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Estimate {
    pub mean: f64,
    pub standard_error: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Comparison {
    pub samples: u64,
    pub baseline: Estimate,
    pub difference: Estimate,
    pub refinement_rms: f64,
}

#[derive(Default, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(crate) struct Moments {
    mean: f64,
    squares: f64,
}

impl Moments {
    pub(crate) fn valid(self, n: u64) -> bool {
        self.mean.is_finite()
            && self.squares.is_finite()
            && self.squares >= 0.
            && (n > 0 || self.mean == 0.)
            && (n > 1 || self.squares == 0.)
    }

    pub(crate) fn push(&mut self, n: f64, x: f64) -> Result<(), Failure> {
        let delta = x - self.mean;

        self.mean += delta / n;
        self.squares += delta * (x - self.mean);

        if !self.mean.is_finite() || !self.squares.is_finite() {
            return Err(Fault::Numerical.into());
        }

        Ok(())
    }

    pub(crate) fn finish(self, n: f64) -> Estimate {
        Estimate {
            mean: self.mean,
            standard_error: (self.squares / (n - 1.0) / n).sqrt(),
        }
    }
}

/// The refinement control uses the same law, seed and observation time.
/// Its difference is a discretisation diagnostic, not a bound on global error.
pub fn compare(
    baseline: &DynamicPlan,
    intervention: Intervention<'_>,
    refined: &DynamicPlan,
    horizon: u64,
    samples: u64,
    laws: &[&dyn CustomLaw],
    mut evaluate: impl FnMut(&mut Run<'_>, u64) -> Result<f64, Failure>,
) -> Result<Comparison, Failure> {
    let root = baseline.realisation;

    let (other, group) = match intervention {
        Intervention::Paired(plan) => (plan, root.group),
        Intervention::Independent { plan, group } if group != root.group => (plan, group),
        _ => return Err(Fault::Incompatible.into()),
    };

    if !(2..=1 << 53).contains(&samples)
        || [other, refined]
            .iter()
            .any(|p| p.hz != baseline.hz || p.start != baseline.start)
    {
        return Err(Fault::Incompatible.into());
    }

    if baseline.refinement_class != refined.refinement_class
        || baseline
            .processes
            .iter()
            .zip(&refined.processes)
            .any(|(a, b)| b.max_step > a.max_step || b.tolerance > a.tolerance)
    {
        return Err(Fault::Incompatible.into());
    }

    let mut control = Moments::default();
    let mut effect = Moments::default();
    let mut error = Moments::default();

    for i in 0..samples {
        let replicate = root.replicate.checked_add(i).ok_or(Fault::Exhausted)?;

        let mut observe = |plan: &DynamicPlan, group| {
            let mut run = Run::replicate(plan, laws, Realisation { replicate, group, ..root })?;
            let x = evaluate(&mut run, horizon)?;

            if !run.complete_through(horizon) {
                return Err(Fault::InvalidTime.into());
            }

            Ok::<_, Failure>(x)
        };

        let x = observe(baseline, root.group)?;
        let y = observe(other, group)?;
        let z = observe(refined, root.group)?;
        let n = (i + 1) as f64;

        control.push(n, x)?;
        effect.push(n, y - x)?;
        error.push(n, (z - x).powi(2))?;
    }

    Ok(Comparison {
        samples,
        baseline: control.finish(samples as f64),
        difference: effect.finish(samples as f64),
        refinement_rms: error.mean.sqrt(),
    })
}
