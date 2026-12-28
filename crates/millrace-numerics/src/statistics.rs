//! Bounded numerical methods. No global random state or implicit missing values.
pub mod computation;
pub mod fourier;
pub mod log_returns;
pub mod nonlinear;
pub mod parabolic;
pub mod pricing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Cancelled,
    InvalidSettings,
    NonFinite,
    Budget(usize),
    Resolution,
    NonIdentifiable,
    Insufficient,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub lower: f64,
    pub upper: f64,
    pub tolerance: f64,
    pub evaluations: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    pub value: f64,
    pub error_estimate: f64,
    pub evaluations: usize,
}

fn check(x: f64) -> Result<f64, Failure> {
    if x.is_finite() {
        Ok(x)
    } else {
        Err(Failure::NonFinite)
    }
}

impl Settings {
    fn validate(self) -> Result<(), Failure> {
        if self.lower < self.upper
            && (self.upper - self.lower).is_finite()
            && self.tolerance.is_finite()
            && self.tolerance > 0.
            && self.evaluations > 0
        {
            Ok(())
        } else {
            Err(Failure::InvalidSettings)
        }
    }

    /// Nested composite trapezoids with Simpson extrapolation. Assumes
    /// a smooth integrand. The reported difference is not a rigorous bound.
    pub fn integrate(self, mut f: impl FnMut(f64) -> f64) -> Result<Estimate, Failure> {
        self.try_integrate(|x| Ok(f(x)))
    }

    pub fn try_integrate(self, mut f: impl FnMut(f64) -> Result<f64, Failure>) -> Result<Estimate, Failure> {
        self.validate()?;

        if self.evaluations < 3 {
            return Err(Failure::Budget(0));
        }

        let width = self.upper - self.lower;
        let mut trap = check(width * (check(f(self.lower)?)? * 0.5 + check(f(self.upper)?)? * 0.5))?;
        let mut n = 1usize;
        let mut last = None;

        while n <= (self.evaluations - 1) / 2 {
            let h = width / n as f64;
            let mut sum = 0.;
            let mut compensation = 0.;

            for i in 0..n {
                let x = self.lower + (i as f64 + 0.5) * h;

                if x <= self.lower || x >= self.upper {
                    return Err(Failure::Resolution);
                }

                let term = check(f(x)?)? - compensation;
                let next = sum + term;

                compensation = (next - sum) - term;
                sum = next;
            }

            n *= 2;

            let fine = check(trap * 0.5 + sum * (h * 0.5))?;
            let value = check(fine + (fine - trap) / 3.)?;

            if let Some(old) = last {
                let delta: f64 = value - old;
                let err = delta.abs() / 15.;

                if err <= self.tolerance {
                    return Ok(Estimate { value, error_estimate: err, evaluations: n + 1 });
                }
            }

            last = Some(value);
            trap = fine;
        }

        Err(Failure::Budget(n + 1))
    }

    /// Bounded golden section for a strictly unimodal objective. Include
    /// the endpoints so a binding constraint is represented exactly.
    pub fn minimize(self, mut objective: impl FnMut(f64) -> f64) -> Result<Minimum, Failure> {
        self.try_minimize(|x| Ok(objective(x)))
    }

    /// Abort a failed or cancelled evaluation without assigning it a
    /// synthetic loss that could bias the next bracket.
    pub fn try_minimize(self, mut objective: impl FnMut(f64) -> Result<f64, Failure>) -> Result<Minimum, Failure> {
        self.validate()?;

        let (mut a, mut b) = (self.lower, self.upper);

        let mut n = 0;
        let mut best = (f64::INFINITY, a);

        let mut call = |x| {
            if n == self.evaluations {
                return Err(Failure::Budget(n));
            }

            n += 1;

            let y = check(objective(x)?)?;

            if y < best.0 {
                best = (y, x)
            }

            Ok(y)
        };

        call(a)?;
        call(b)?;

        let fraction = (5f64.sqrt() - 1.) / 2.;
        let mut c = b - fraction * (b - a);
        let mut d = a + fraction * (b - a);
        let mut fc = call(c)?;
        let mut fd = call(d)?;

        while b - a > self.tolerance {
            if !(a < c && c < d && d < b) {
                return Err(Failure::Resolution);
            }

            if fc <= fd {
                b = d;
                d = c;
                fd = fc;
                c = b - fraction * (b - a);
                fc = call(c)?;
            } else {
                a = c;
                c = d;
                fc = fd;
                d = a + fraction * (b - a);
                fd = call(d)?;
            }
        }

        Ok(Minimum {
            parameter: best.1,
            loss: best.0,
            width: b - a,
            evaluations: n,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Minimum {
    pub parameter: f64,
    pub loss: f64,
    pub width: f64,
    pub evaluations: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub intercept: f64,
    pub slope: f64,
    pub residual_sum: f64,
    pub slope_se: Option<f64>,
    pub constrained: bool,
}

/// Two-pass residual check after centred streaming covariance. The usual
/// slope SE assumes independent homoscedastic residuals and an interior fit.
pub fn calibrate(data: &[(f64, f64)], bounds: [f64; 2]) -> Result<Fit, Failure> {
    calibrate_pairs(data.iter().copied(), bounds)
}

/// Iterate over the same immutable points twice without allocating a row buffer.
pub fn calibrate_pairs(
    data: impl ExactSizeIterator<Item = (f64, f64)> + Clone,
    bounds: [f64; 2],
) -> Result<Fit, Failure> {
    let [lo, hi] = bounds;

    if !(lo < hi && lo.is_finite() && hi.is_finite()) {
        return Err(Failure::InvalidSettings);
    }

    if data.len() < 2 {
        return Err(Failure::Insufficient);
    }

    let (mut mx, mut my, mut xx, mut xy) = (0., 0., 0., 0.);

    for (i, (x, y)) in data.clone().enumerate() {
        let dx = check(x)? - mx;
        let dy = check(y)? - my;
        let n = (i + 1) as f64;

        mx += dx / n;
        my += dy / n;
        xx += dx * (x - mx);
        xy += dx * (y - my);
    }

    if check(xx)? <= 0. {
        return Err(Failure::NonIdentifiable);
    }

    let slope = check(xy / xx)?.clamp(lo, hi);
    let intercept = check((-slope).mul_add(mx, my))?;
    let constrained = slope == lo || slope == hi;
    let residual_sum = check(data.clone().map(|(x, y)| (y - slope.mul_add(x, intercept)).powi(2)).sum())?;

    let slope_se = if data.len() > 2 && !constrained {
        Some(check((residual_sum / (data.len() - 2) as f64 / xx).sqrt())?)
    } else {
        None
    };

    Ok(Fit {
        intercept,
        slope,
        residual_sum,
        slope_se,
        constrained,
    })
}

/// Independent draws supplied by replicate number. A failed draw aborts.
pub fn monte_carlo(samples: usize, mut draw: impl FnMut(usize) -> Result<f64, Failure>) -> Result<Estimate, Failure> {
    if samples < 2 {
        return Err(Failure::Insufficient);
    }

    let (mut value, mut squares) = (0., 0.);

    for i in 0..samples {
        let x = check(draw(i)?)?;
        let delta = x - value;

        value = check(value + delta / (i + 1) as f64)?;
        squares = check(squares + delta * (x - value))?;
    }

    let error_estimate = check((squares / (samples - 1) as f64 / samples as f64).sqrt())?;

    Ok(Estimate { value, error_estimate, evaluations: samples })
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

/// Minimize a sum of losses in observation order. A constant objective
/// over the entire search is insufficient evidence of an optimum.
pub fn fit_scalar(
    settings: Settings,
    rows: usize,
    mut loss: impl FnMut(f64, usize) -> Result<f64, Failure>,
) -> Result<Minimum, Failure> {
    if rows == 0 {
        return Err(Failure::Insufficient);
    }

    let mut largest = f64::NEG_INFINITY;

    let fit = settings.try_minimize(|trial| {
        let mut sum = Sum::default();

        for row in 0..rows {
            sum.push(check(loss(trial, row)?)?);
        }

        largest = largest.max(sum.total);

        Ok(sum.total)
    })?;

    if largest <= fit.loss {
        return Err(Failure::NonIdentifiable);
    }

    Ok(fit)
}
