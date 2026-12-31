use millrace_symbols::dynamics::{Driver, Dynamics, Integral, Law, Method, Process};
use serde::{Deserialize, Serialize};

use crate::{Path, RandomError, Stream};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct HistoryPoint {
    pub tick: u64,
    pub value: f64,
}

/// Custom laws may need a complete history, finite sufficient statistics,
/// or a recorded path. A proposal has no authority to commit or publish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interpretation {
    pub law: u64,
    pub version: u32,
    pub method: Method,
    pub integral: Integral,
    pub history: bool,
    pub refinable: bool,
}

pub struct Trial<'a> {
    pub from: u64,
    pub to: u64,
    pub hz: u64,
    pub value: f64,
    pub history: &'a [HistoryPoint],
    pub stream: Option<Stream>,
    pub path: Option<Path>,
    pub tolerance: f64,
}

pub trait CustomLaw: Send + Sync {
    /// Stable identity of the implementation and every fixed input.
    /// Equal versions with different parameters must differ here.
    fn configuration(&self) -> [u8; 32];

    fn interpretation(&self) -> Interpretation;

    /// Value at the proposed endpoint and a nonnegative local error estimate.
    /// The implementation must be pure and use only the supplied path or fixed model data.
    fn trial(&self, input: Trial<'_>) -> Result<(f64, f64), RandomError>;
}

pub fn validate_process(p: &Process, driver: Option<&Driver>) -> Result<(), RandomError> {
    let finite = |x: f64| x.is_finite();
    let positive = |x: f64| x > 0.0 && finite(x);

    let valid = match (p.dynamics, p.method, p.integral) {
        (Dynamics::Affine { intercept, slope }, Method::Linear, Integral::Pathwise) => {
            finite(intercept) && slope == 0.0 && p.links.is_empty() && driver.is_none()
        }
        (Dynamics::Affine { intercept, slope }, Method::AdaptiveHeun, Integral::Pathwise) => {
            finite(intercept) && finite(slope) && driver.is_none()
        }
        (Dynamics::Diffusion { drift, volatility, .. }, Method::EulerMaruyama, Integral::Ito)
        | (Dynamics::Diffusion { drift, volatility, .. }, Method::StochasticHeun, Integral::Stratonovich) => {
            finite(drift)
                && finite(volatility)
                && volatility >= 0.0
                && matches!(driver.map(|d| d.law), Some(Law::Normal { mean: 0.0, deviation: 1.0 }))
        }
        (Dynamics::CompoundPoisson { intensity, jump, drift }, Method::Increments, Integral::Pathwise) => {
            positive(intensity)
                && finite(jump)
                && finite(drift)
                && matches!(driver.map(|d|d.law),Some(Law::Poisson{mean}) if mean==intensity)
        }
        (Dynamics::Gamma { activity, scale }, Method::Increments, Integral::Pathwise) => {
            positive(activity)
                && positive(scale)
                && matches!(driver.map(|d|d.law),Some(Law::Gamma{activity:a,scale:b}) if a==activity&&b==scale)
        }
        (
            Dynamics::Levy {
                drift,
                volatility,
                cutoff,
                small_variance,
                gaussian_tail,
            },
            Method::Increments,
            Integral::Pathwise,
        ) => {
            let mut keys = std::collections::BTreeSet::new();

            matches!(driver.map(|d| d.law), Some(Law::Levy))
                && finite(drift)
                && finite(volatility)
                && volatility >= 0.0
                && (0.0..=1.0).contains(&cutoff)
                && finite(small_variance)
                && small_variance >= 0.0
                && (cutoff > 0.0 || small_variance == 0.0 && !gaussian_tail)
                && p.jumps.iter().all(|bin| {
                    keys.insert(bin.key) && positive(bin.intensity) && finite(bin.size) && bin.size.abs() > cutoff
                })
        }
        (Dynamics::Hazard { intensity, threshold }, Method::IntegratedHazard, Integral::Pathwise) => {
            finite(intensity)
                && intensity >= 0.0
                && p.initial == 0.0
                && p.guard
                    .is_some_and(|g| g.inclusive && g.direction == millrace_symbols::dynamics::Direction::Rising)
                && match threshold {
                    Some(x) => positive(x) && driver.is_none(),
                    None => matches!(driver.map(|d| d.law), Some(Law::Exponential { rate: 1.0 })),
                }
        }
        (Dynamics::Custom { version, .. }, Method::Custom { version: v, .. }, _) => version > 0 && v > 0,
        _ => false,
    };

    if !valid
        || !p.jumps.is_empty() && !matches!(p.dynamics, Dynamics::Levy { .. })
        || p.max_step == 0
        || !positive(p.tolerance)
        || !finite(p.initial)
        || p.guard.is_some_and(|g| !finite(g.level))
        || !p.links.is_empty() && p.method != Method::AdaptiveHeun
    {
        return Err(RandomError::Incompatible);
    }

    Ok(())
}
