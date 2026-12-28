//! Gaussian independent increments for an explicitly selected historical
//! log-price series. Prices share a fixed physical scale which cancels.
use super::{Failure, check};
use crate::Rational;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogFit {
    /// Mean log increment per second. This is not a pricing drift.
    pub drift: f64,
    pub volatility: f64,
    pub log_likelihood: f64,
    pub elapsed_seconds: f64,
    pub increments: usize,
    /// Inverse expected information in (log drift, volatility) order.
    /// The off-diagonal entries are exactly zero for this model.
    pub variance: [f64; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Innovation {
    pub end: u64,
    pub seconds: f64,
    pub log_return: f64,
    pub standardized: f64,
}

/// Log of the price ratio b/a, given positive coefficients at the same scale.
pub fn log_ratio(a: i64, b: i64) -> Result<f64, Failure> {
    if a <= 0 || b <= 0 {
        return Err(Failure::InvalidSettings);
    }

    // Subtract in integer space first. Adjacent prices above 2^53 can
    // have identical rounded f64 representations. Avoid log1p(-1) for
    // very large falls by taking the reciprocal and changing the sign.
    let magnitude = ((a.abs_diff(b) as f64) / a.min(b) as f64).ln_1p();

    Ok(if a > b {
        -magnitude
    } else {
        magnitude
    })
}

#[derive(Default)]
struct Sum {
    total: f64,
    correction: f64,
}

impl Sum {
    fn push(&mut self, value: f64) {
        let v = value - self.correction;
        let next = self.total + v;

        self.correction = (next - self.total) - v;
        self.total = next;
    }
}

fn seconds(tick: Rational) -> Result<f64, Failure> {
    if tick.numerator() <= 0 {
        return Err(Failure::InvalidSettings);
    }

    Ok(tick.numerator() as f64 / tick.denominator() as f64)
}

/// Fit X(t+dt)-X(t) ~ N(drift * dt, volatility^2 * dt). No resampling,
/// interpolation, annualisation or assumption about a pricing measure.
pub fn fit(prices: &[(u64, i64)], tick: Rational) -> Result<LogFit, Failure> {
    let scale = seconds(tick)?;

    if prices.len() < 3 {
        return Err(Failure::Insufficient);
    }

    let first = prices[0];
    let last = prices[prices.len() - 1];
    let ticks = last.0.checked_sub(first.0).filter(|&v| v > 0).ok_or(Failure::InvalidSettings)?;
    let elapsed_seconds = check(ticks as f64 * scale)?;
    let drift = check(log_ratio(first.1, last.1)? / elapsed_seconds)?;
    let mut identified = false;
    let mut squares = Sum::default();
    let mut log_time = Sum::default();

    for &[(t, a), (u, b)] in prices.array_windows::<2>() {
        let delta = u.checked_sub(t).filter(|&v| v > 0).ok_or(Failure::InvalidSettings)?;
        let dt = delta as f64 * scale;
        let change = log_ratio(a, b)?;
        let residual = (-drift).mul_add(dt, change);

        // Numerical noise in a deterministic trend is not evidence
        // of a positive diffusion coefficient.
        identified |= residual.abs() > 8.0 * f64::EPSILON * change.abs().max((drift * dt).abs());

        squares.push(residual * residual / dt);
        log_time.push(dt.ln());
    }

    let increments = prices.len() - 1;
    let n = increments as f64;
    let variance = check(squares.total / n)?;

    if !identified || variance <= 0.0 {
        return Err(Failure::NonIdentifiable);
    }

    let log_likelihood = check(-0.5 * (n * (1.0 + std::f64::consts::TAU.ln() + variance.ln()) + log_time.total))?;

    Ok(LogFit {
        drift,
        volatility: variance.sqrt(),
        elapsed_seconds,
        increments,
        log_likelihood,
        variance: [
            check(variance / elapsed_seconds)?,
            check(variance / (2.0 * n))?,
        ],
    })
}

impl LogFit {
    pub fn innovation(self, a: (u64, i64), b: (u64, i64), tick: Rational) -> Result<Innovation, Failure> {
        let dt = b.0.checked_sub(a.0).filter(|&v| v > 0).ok_or(Failure::InvalidSettings)?;
        let seconds = dt as f64 * seconds(tick)?;
        let log_return = log_ratio(a.1, b.1)?;
        let standardized = check((-self.drift).mul_add(seconds, log_return) / (self.volatility * seconds.sqrt()))?;

        Ok(Innovation { end: b.0, seconds, log_return, standardized })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_irregular_likelihood_control() {
        // Returns ln 2, -ln 2 over one and four seconds. The common
        // volatility squared is (ln 2)^2 * (1 + 1/4) / 2.
        let prices = [(0, 100), (10, 200), (50, 100)];
        let tick = Rational::new(1, 10).unwrap();
        let fitted = fit(&prices, tick).unwrap();
        let variance = 2_f64.ln().powi(2) * 0.625;

        assert_eq!(fitted.drift, 0.0);
        assert_eq!(fitted.elapsed_seconds, 5.0);
        assert!((fitted.volatility.powi(2) - variance).abs() < 1e-14);
        assert!((fitted.log_likelihood + 1.0 + (std::f64::consts::TAU * variance * 2.).ln()).abs() < 1e-14);

        let residuals: f64 = prices
            .array_windows::<2>()
            .map(|&[a, b]| fitted.innovation(a, b, tick).unwrap().standardized.powi(2))
            .sum();

        assert!((residuals - 2.0).abs() < 1e-14);
    }

    #[test]
    fn large_nearby_prices_and_negative_controls() {
        let n = i64::MAX;

        assert!(fit(&[(0, n), (1, n - 1), (2, n)], 1.into()).unwrap().volatility > 0.);
        assert!(log_ratio(n, 1).unwrap().is_finite());
        assert_eq!(fit(&[(0, 1), (1, 3), (2, 9)], 1.into()), Err(Failure::NonIdentifiable));
        assert_eq!(fit(&[(0, 1), (1, 1), (2, 1)], 1.into()), Err(Failure::NonIdentifiable));
        assert_eq!(fit(&[(0, 1), (1, 2)], 1.into()), Err(Failure::Insufficient));

        for bad in [
            [(0, 1), (0, 2), (2, 3)],
            [(0, 1), (1, 0), (2, 3)],
            [(2, 1), (1, 3), (3, 2)],
        ] {
            assert_eq!(fit(&bad, 1.into()), Err(Failure::InvalidSettings));
        }
    }
}
