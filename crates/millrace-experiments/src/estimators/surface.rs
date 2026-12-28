//! Advance each path through all requested maturities. The state can
//! carry running extrema, integrated factors or previous cashflows.
use super::{Failure, finite};

pub fn simulate<S>(
    states: &mut [S],
    times: &[f64],
    mut advance: impl FnMut(usize, usize, f64, f64, &mut S) -> Result<(), Failure>,
    mut observe: impl FnMut(usize, &[S]) -> Result<(), Failure>,
) -> Result<(), Failure> {
    if states.is_empty()
        || times.is_empty()
        || times[0] <= 0.
        || times.iter().any(|t| !t.is_finite())
        || times.windows(2).any(|p| p[1] <= p[0])
    {
        return Err(Failure::InvalidSettings);
    }

    let mut previous = 0.;

    for (m, &t) in times.iter().enumerate() {
        for (i, s) in states.iter_mut().enumerate() {
            advance(i, m, previous, t, s)?;
        }

        observe(m, states)?;
        previous = t;
    }

    Ok(())
}

/// Average positive parts at sorted strikes, with path-specific
/// discounting. The scratch pairs are (underlying, discount factor).
/// Integrate the empirical survival function downwards. This avoids
/// cancellation from subtracting two large terminal sums near a strike.
pub fn calls(scratch: &mut [(f64, f64)], strikes: &[f64], out: &mut [f64]) -> Result<(), Failure> {
    if scratch.is_empty()
        || strikes.is_empty()
        || out.len() != strikes.len()
        || strikes.iter().any(|x| !x.is_finite())
        || strikes.windows(2).any(|p| p[0] > p[1])
        || scratch.iter().any(|(x, d)| !x.is_finite() || !d.is_finite() || *d < 0.)
    {
        return Err(Failure::InvalidSettings);
    }

    scratch.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));

    let mut i = scratch.len();
    let mut previous = scratch[i - 1].0;
    let mut weight = 0.;
    let mut price = 0.;

    for (&strike, dst) in strikes.iter().zip(out).rev() {
        while i > 0 && scratch[i - 1].0 > strike {
            i -= 1;

            let (x, d) = scratch[i];

            price = finite(price + (previous - x) * weight)?;
            weight = finite(weight + d)?;
            previous = x;
        }

        if i < scratch.len() {
            price = finite(price + (previous - strike) * weight)?;
            previous = strike;
        }

        *dst = price / scratch.len() as f64;
    }

    Ok(())
}
