//! Poisson draws shared by isolated events and the independent roots of count paths.
use crate::RandomError;
use rand::{Rng, distributions::Open01};
use rand_distr::{Distribution, Poisson};

pub(super) const EXACT: f64 = (1_u64 << f64::MANTISSA_DIGITS) as f64;

pub(super) fn draw(mean: f64, rng: &mut impl Rng) -> Result<f64, RandomError> {
    if !mean.is_finite() || mean < 0. {
        return Err(RandomError::InvalidLaw);
    }

    if mean == 0. {
        return Ok(0.);
    }

    if mean > EXACT {
        return Err(RandomError::NonFinite);
    }

    // Knuth's product test returns -1 if exp(-mean) rounds to 1.
    // Compare exponential arrival times in that regime.
    if (-mean).exp() == 1. {
        let mut elapsed = 0.;
        let mut n = 0.;

        loop {
            let wait: f64 = rng.sample(rand_distr::Exp1);

            elapsed += wait;

            if elapsed > mean {
                return Ok(n);
            }

            n += 1.;
        }
    }

    // Preserve the established stream for every previously admitted mean.
    // Beyond it the difference of two log factorials loses precision.
    if mean <= 1e12 {
        return Ok(Poisson::new(mean).map_err(|_| RandomError::InvalidLaw)?.sample(rng));
    }

    // Hörmann's transformed rejection algorithm (PTRS). Center the proposal
    // before rounding to keep the unit lattice even near the precision boundary.
    let b = 0.931 + 2.53 * mean.sqrt();
    let a = -0.059 + 0.02483 * b;
    let inverse_alpha = 1.1239 + 1.1328 / (b - 3.4);
    let vr = 0.9277 - 3.6224 / (b - 2.);
    let base = mean.floor() as i64;

    loop {
        let u = rng.sample::<f64, _>(Open01) - 0.5;
        let v: f64 = rng.sample(Open01);
        let s = 0.5 - u.abs();

        if s == 0. || (s < 0.013 && v > s) {
            continue;
        }

        let offset = ((2. * a / s + b) * u + 0.43 + mean.fract()).floor();

        let Some(k) = base.checked_add(offset as i64).filter(|k| *k >= 0) else {
            continue;
        };

        if !(s >= 0.07 && v <= vr) && (v * inverse_alpha / (a / (s * s) + b)).ln() > log_mass(k as f64, mean) {
            continue;
        }

        return (k <= EXACT as i64).then_some(k as f64).ok_or(RandomError::NonFinite);
    }
}

fn log_mass(k: f64, mean: f64) -> f64 {
    if k == 0. {
        return -mean;
    }

    // Near the mode, evaluate k log(k / mean) - k + mean using the
    // odd-power expansion of log((1 + v) / (1 - v)). Elsewhere direct
    // subtraction is well conditioned. PTRS here only sees large means.
    let delta = k - mean;
    let v = delta / (k + mean);

    let deviance = if v.abs() < 0.5 {
        let mut d = delta * v;
        let mut term = 2. * k * v;
        let mut divisor = 3.;

        loop {
            term *= v * v;

            let next = d + term / divisor;

            if next == d {
                break d;
            }

            d = next;
            divisor += 2.;
        }
    } else {
        k * (k / mean).ln() - delta
    };

    -deviance - 0.5 * (std::f64::consts::TAU * k).ln() - 1. / (12. * k)
}
