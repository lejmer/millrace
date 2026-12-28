//! European pricing controls under a cash numeraire. The deterministic
//! rates, risk-neutral event probability and event time are supplied
//! explicitly. No physical drift enters any of these valuations.
use crate::statistics::{Failure, check};

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
pub enum Side {
    Call,
    Put,
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Contract {
    pub side: Side,
    pub strike: f64,
    pub years: f64,
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Market {
    pub spot: f64,
    pub rate: f64,
    pub yield_rate: f64,
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Event {
    pub years: f64,
    pub probability: f64,
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub enum Law {
    Diffusion {
        sigma: f64,
    },
    /// The volatility switches at most once, independently of W.
    Regime {
        event: Event,
        base: f64,
        high: f64,
    },
    /// A scheduled independent two-point multiplier with mean one.
    Jump {
        event: Event,
        sigma: f64,
        loss: f64,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Value {
    pub price: f64,
    /// Base volatility, then high volatility or jump loss. Diffusion
    /// uses only the first entry.
    pub sensitivities: [f64; 2],
}

#[derive(Clone, Copy, Debug)]
struct Branch {
    prepaid: f64,
    deviation: f64,
    // Partial derivatives of prepaid and root integrated variance.
    ds: f64,
    dv: [f64; 2],
}

#[derive(Clone, Copy, Debug)]
pub struct Distribution {
    low: Branch,
    high: Branch,
    probability: f64,
    discounted_strike: f64,
    side: Side,
}

impl Market {
    pub fn distribution(self, contract: Contract, law: Law) -> Result<Distribution, Failure> {
        let t = contract.years;

        if ![self.spot, contract.strike, t].iter().all(|&x| x > 0. && x.is_finite())
            || !self.rate.is_finite()
            || !self.yield_rate.is_finite()
        {
            return Err(Failure::InvalidSettings);
        }

        let s = check(self.spot * (-self.yield_rate * t).exp())?;
        let k = check(contract.strike * (-self.rate * t).exp())?;

        let sigma = match law {
            Law::Diffusion { sigma } | Law::Jump { sigma, .. } => sigma,
            Law::Regime { base, .. } => base,
        };

        if !(sigma > 0. && sigma.is_finite()) {
            return Err(Failure::InvalidSettings);
        }

        let mut low = Branch {
            prepaid: s,
            deviation: check(sigma * t.sqrt())?,
            ds: 0.,
            dv: [t.sqrt(), 0.],
        };

        let mut high = low;
        let mut probability = 0.;

        if let Law::Jump { event, .. } | Law::Regime { event, .. } = law {
            let p = event.probability;

            if !(p > 0. && p < 1. && event.years > 0. && event.years.is_finite()) {
                return Err(Failure::InvalidSettings);
            }

            if t >= event.years {
                probability = p;
            }

            match law {
                Law::Regime { high: vol, .. } => {
                    if !(vol > sigma && vol.is_finite()) {
                        return Err(Failure::InvalidSettings);
                    }

                    if t > event.years {
                        let after = t - event.years;

                        high.deviation = check((sigma * event.years.sqrt()).hypot(vol * after.sqrt()))?;

                        high.dv = [
                            sigma * event.years / high.deviation,
                            vol * after / high.deviation,
                        ];
                    }
                }
                Law::Jump { loss, .. } => {
                    if !(0.0..1.0).contains(&loss) {
                        return Err(Failure::InvalidSettings);
                    }

                    if t >= event.years {
                        high.ds = -s;
                        high.prepaid = s * (1. - loss);
                        low.ds = check(s * p / (1. - p))?;
                        low.prepaid = check(s + loss * low.ds)?;
                    }
                }
                _ => unreachable!(),
            }
        }

        if k <= 0. || low.prepaid <= 0. || high.prepaid <= 0. || low.deviation <= 0. || high.deviation <= 0. {
            return Err(Failure::Resolution);
        }

        Ok(Distribution {
            low,
            high,
            probability,
            discounted_strike: k,
            side: contract.side,
        })
    }
}

fn cdf(x: f64) -> f64 {
    0.5 * libm::erfc(-x * std::f64::consts::FRAC_1_SQRT_2)
}

impl Branch {
    fn analytic(self, k: f64, side: Side) -> Result<Value, Failure> {
        let s = self.prepaid;
        let v = self.deviation;

        let log = if (s - k).abs() < 0.5 * k {
            ((s - k) / k).ln_1p()
        } else {
            s.ln() - k.ln()
        };

        let d = log / v;
        let a = d + 0.5 * v;
        let b = d - 0.5 * v;

        let (price, delta) = match side {
            Side::Call => (s * cdf(a) - k * cdf(b), cdf(a)),
            Side::Put => (k * cdf(-b) - s * cdf(-a), -cdf(-a)),
        };

        let vega = s * (-0.5 * a * a).exp() / (2. * std::f64::consts::PI).sqrt();

        if check(price)? < 0. {
            return Err(Failure::Resolution);
        }

        Ok(Value {
            price,
            sensitivities: [
                check(vega * self.dv[0])?,
                check(vega * self.dv[1] + delta * self.ds)?,
            ],
        })
    }
}

impl Distribution {
    pub fn analytic(self) -> Result<Value, Failure> {
        let a = self.low.analytic(self.discounted_strike, self.side)?;
        let b = self.high.analytic(self.discounted_strike, self.side)?;
        let mix = |x, y| check((1. - self.probability) * x + self.probability * y);

        Ok(Value {
            price: mix(a.price, b.price)?,
            sensitivities: [
                mix(a.sensitivities[0], b.sensitivities[0])?,
                mix(a.sensitivities[1], b.sensitivities[1])?,
            ],
        })
    }

    /// The caller supplies one independent uniform and one standard
    /// normal. Reusing the pair across laws defines explicit coupling.
    pub fn payoff(self, u: f64, z: f64) -> Result<f64, Failure> {
        self.payoff_with_discount(u, z, 1.)
    }

    fn payoff_with_discount(self, u: f64, z: f64, factor: f64) -> Result<f64, Failure> {
        if !(0.0..1.0).contains(&u) || !z.is_finite() {
            return Err(Failure::InvalidSettings);
        }

        let branch = if u < self.probability {
            self.high
        } else {
            self.low
        };

        let v = branch.deviation;
        let terminal = check(branch.prepaid * check(v * (z - 0.5 * v))?.exp())?;
        let strike = check(self.discounted_strike * factor)?;

        if strike <= 0. {
            return Err(Failure::Resolution);
        }

        let spread = terminal - strike;

        Ok(match self.side {
            Side::Call => spread.max(0.),
            Side::Put => (-spread).max(0.),
        })
    }
}

/// Independent Ho–Lee short-rate innovation under the cash numeraire.
/// The deterministic shift fits the observed discount at each expiry.
/// For a European payoff only the integral up to maturity is needed.
#[derive(Clone, Copy, Debug)]
pub struct DiscountRisk {
    deviation: f64,
}

impl DiscountRisk {
    pub fn deviation(self) -> f64 {
        self.deviation
    }

    pub fn ho_lee(years: f64, volatility: f64) -> Result<Self, Failure> {
        if !(years.is_finite() && years > 0. && volatility.is_finite() && volatility >= 0.) {
            return Err(Failure::InvalidSettings);
        }

        // Var[integral W(t) dt] = T^3 / 3.
        let deviation = check(volatility * years * (years / 3.).sqrt())?;

        if volatility > 0. && deviation == 0. {
            return Err(Failure::Resolution);
        }

        Ok(Self { deviation })
    }

    /// The discounted stock cancels the money-market account. Only
    /// the discounted strike changes, by a mean-one lognormal factor.
    pub fn factor(self, normal: f64) -> Result<f64, Failure> {
        let v = self.deviation;
        let factor = check(check(-v * (normal + 0.5 * v))?.exp())?;

        if factor == 0. {
            return Err(Failure::Resolution);
        }

        Ok(factor)
    }

    pub fn payoff(self, distribution: Distribution, u: f64, equity: f64, rate: f64) -> Result<f64, Failure> {
        distribution.payoff_with_discount(u, equity, self.factor(rate)?)
    }

    /// Independent lognormal legs give the sum of variances in the
    /// ratio. Apply the chain rule to the existing equity sensitivities.
    pub fn analytic(self, mut distribution: Distribution) -> Result<Value, Failure> {
        for branch in [&mut distribution.low, &mut distribution.high] {
            let combined = check(branch.deviation.hypot(self.deviation))?;

            for derivative in &mut branch.dv {
                *derivative *= branch.deviation / combined;
            }

            branch.deviation = combined;
        }

        distribution.analytic()
    }
}
