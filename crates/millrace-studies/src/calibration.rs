//! Fit deterministic pricing laws to a single, synchronized option chain.
//! Decode and authorize once. Only numerical columns enter each refit.
use crate::estimation::{Error, Projection, Sample};
use millrace_base::Cancellation;
use millrace_core::ColumnId;
use millrace_data::{Access, Fact, Observation, Snapshot, Time};
use millrace_model_ir::data::Purpose;
pub use millrace_numerics::statistics::pricing::{Contract, Event, Law, Market, Side};
use millrace_numerics::statistics::{
    Failure,
    nonlinear::{Fit, Rejected, Settings},
};
use millrace_symbols::{Domain, ScalarValue, Type};
use std::sync::Arc;

pub mod authored;
mod comparison;
mod curve;

pub use curve::{Curve, Segment};

pub use comparison::{Comparison, Design, Evaluation, Search, Trial};

#[derive(Clone, Copy, Debug)]
pub struct Columns<T = ColumnId> {
    pub strike: T,
    pub call: T,
    pub expiry: T,
    pub bid: T,
    pub ask: T,
}

#[derive(Clone, Debug)]
pub struct Identity {
    pub fingerprint: [u8; 32],
    /// Sequence keys reserved for scoring only, in canonical order.
    pub withheld: Arc<[u64]>,
    pub columns: Columns,
    pub sample: Sample,
    pub price: Type,
    pub market: Market,
    pub curve: Option<Arc<Curve>>,
}

#[derive(Clone, Copy, Debug)]
pub struct Quote {
    pub fact: Fact,
    pub available: Time,
    pub contract: Contract,
    pub rate: f64,
    pub bid: f64,
    pub ask: f64,
}

impl Quote {
    pub fn market(self, base: Market) -> Market {
        Market { rate: self.rate, ..base }
    }

    pub fn midpoint(self) -> f64 {
        self.bid + 0.5 * (self.ask - self.bid)
    }

    pub fn half_spread(self) -> f64 {
        (self.ask - self.bid) * 0.5
    }
}

pub struct Surface {
    identity: Arc<Identity>,
    quotes: Vec<Quote>,
}

#[derive(Clone, Copy, Debug)]
pub enum Alternative {
    Regime(Event),
    Jump(Event),
}

#[derive(Clone, Copy, Debug)]
pub struct Residual {
    pub quote: Quote,
    pub price: f64,
    pub error: f64,
    pub scaled: f64,
    pub inside: bool,
    /// Linearized price response to a unit Euclidean shock in the
    /// normalized training midpoints, conditional on the fitted family.
    pub local_scale: Option<f64>,
}

#[derive(Debug)]
pub struct Calibration<const N: usize> {
    pub identity: Arc<Identity>,
    pub initial: [f64; N],
    pub settings: Settings<N>,
    pub law: Law,
    pub fit: Fit<N>,
    pub residuals: Vec<Residual>,
}

#[derive(Debug)]
pub enum Rejection {
    Kernel(millrace_execution_ir::kernel_math::Problem),
    Protected,
    Incompatible,
    Solver(Rejected),
    Score(Failure),
}

fn price(row: Observation<'_>, column: ColumnId, ty: &Type) -> Result<f64, Error> {
    // Exact storage coefficients are retained by the pinned snapshot.
    // Reject integer conversion that could collapse a one-tick spread.
    let (a, b) = match row.value(column, ty)? {
        Some(ScalarValue::Integer(v)) => (v, 1),
        Some(ScalarValue::Ratio { numerator, denominator }) => (numerator, denominator),
        _ => return Err(Error::Invalid(row.fact().key)),
    };

    if !(0..=1 << 53).contains(&a) || b <= 0 {
        return Err(Error::Invalid(row.fact().key));
    }

    Ok(a as f64 / b as f64)
}

impl Surface {
    /// One economic timestamp, one entity. Sequence identifies an option.
    /// Prices and prepaid spot share the selected column's storage units.
    pub fn prepare(
        snapshot: &Snapshot,
        access: &dyn Access,
        sample: Sample,
        columns: Columns,
        market: Market,
        limit: usize,
        stop: &dyn Cancellation,
    ) -> Result<Self, Error> {
        Self::prepare_market(snapshot, access, sample, columns, (market, None), limit, stop)
    }

    pub fn prepare_market(
        snapshot: &Snapshot,
        access: &dyn Access,
        sample: Sample,
        columns: Columns,
        terms: (Market, Option<Arc<Curve>>),
        limit: usize,
        stop: &dyn Cancellation,
    ) -> Result<Self, Error> {
        Self::project(
            &mut Projection::physical(snapshot, access, columns.strike),
            sample,
            columns,
            terms,
            limit,
            stop,
        )
    }

    pub fn project(
        input: &mut Projection<'_>,
        sample: Sample,
        columns: Columns,
        (market, curve): (Market, Option<Arc<Curve>>),
        limit: usize,
        stop: &dyn Cancellation,
    ) -> Result<Self, Error> {
        let snapshot = input.snapshot;
        let access = input.access;

        if let Some(strip) = &curve {
            let at = strip.sample();

            if at.known_at != sample.known_at || at.tick_seconds != sample.tick_seconds || at.window != sample.window {
                return Err(Error::Alignment);
            }
        }

        let c = columns;
        let price_type = snapshot.ty(c.strike)?;
        let integer = Type::number(Domain::Int);

        if !matches!(price_type, Type::Number(Domain::Int | Domain::Rational, _))
            || snapshot.ty(c.bid)? != price_type
            || snapshot.ty(c.ask)? != price_type
            || snapshot.ty(c.call)? != &Type::Bool
            || snapshot.ty(c.expiry)? != &integer
            || c.strike == c.bid
            || c.strike == c.ask
            || c.bid == c.ask
            || [c.strike, c.bid, c.ask].contains(&c.expiry)
            || sample.tick_seconds.numerator() <= 0
            || sample.window.start.checked_add(1) != Some(sample.window.end)
            || sample.window.start > sample.known_at.tick
            || !market.spot.is_finite()
            || market.spot <= 0.
            || !market.rate.is_finite()
            || !market.yield_rate.is_finite()
        {
            return Err(Error::Alignment);
        }

        let seconds = sample.tick_seconds.numerator() as f64 / sample.tick_seconds.denominator() as f64;
        let mut quotes = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        let at = sample.known_at;
        let view = snapshot.view(at, access);

        if stop.cancelled() {
            return Err(Error::Cancelled);
        }

        for row in view.window(sample.entity, sample.window.start, sample.window.end)? {
            if stop.cancelled() {
                return Err(Error::Cancelled);
            }

            if quotes.len() >= limit {
                return Err(Error::Limit);
            }

            input.validate(row)?;

            let fact = row.fact();
            let bad = || Error::Invalid(fact.key);

            let Some(ScalarValue::Boolean(call)) = row.value(c.call, &Type::Bool)? else {
                return Err(bad());
            };

            let Some(ScalarValue::Integer(expiry)) = row.value(c.expiry, &integer)? else {
                return Err(bad());
            };

            let remaining = u64::try_from(expiry)
                .ok()
                .and_then(|end| end.checked_sub(at.tick))
                .ok_or_else(bad)?;

            let years = remaining as f64 * seconds / (365. * 86400.);
            let strike = price(row, c.strike, price_type)?;
            let bid = price(row, c.bid, price_type)?;
            let ask = price(row, c.ask, price_type)?;

            let side = if call {
                Side::Call
            } else {
                Side::Put
            };

            if remaining == 0
                || remaining > 1 << 53
                || strike <= 0.
                || ask <= bid
                || !seen.insert((expiry, call, strike.to_bits()))
            {
                return Err(bad());
            }

            let s = market.spot * (-market.yield_rate * years).exp();

            let rate = match &curve {
                Some(strip) => strip.rate(expiry as u64)?,
                None => market.rate,
            };

            let k = strike * (-rate * years).exp();

            let (lower, upper) = if call {
                (s - k, s)
            } else {
                (k - s, k)
            };

            if !s.is_finite() || !k.is_finite() || s <= 0. || k <= 0. || ask < lower || bid > upper {
                return Err(bad());
            }

            quotes.push(Quote {
                fact,
                available: row.available(),
                contract: Contract { side, strike, years },
                rate,
                bid,
                ask,
            });
        }

        if quotes.is_empty() {
            return Err(Failure::Insufficient.into());
        }

        Ok(Self {
            identity: Identity {
                fingerprint: snapshot.fingerprint(),
                withheld: Arc::default(),
                columns,
                sample,
                price: price_type.clone(),
                market,
                curve,
            }
            .into(),
            quotes,
        })
    }

    pub fn quotes(&self) -> &[Quote] {
        &self.quotes
    }

    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    pub fn score(&self, law: Law, stop: &dyn Cancellation) -> Result<Vec<Residual>, Failure> {
        self.score_with::<0>(law, None, stop)
    }

    fn score_with<const N: usize>(
        &self,
        law: Law,
        information: Option<&[[f64; N]; N]>,
        stop: &dyn Cancellation,
    ) -> Result<Vec<Residual>, Failure> {
        self.quotes
            .iter()
            .map(|&quote| {
                if stop.cancelled() {
                    return Err(Failure::Cancelled);
                }

                let value = quote
                    .market(self.identity.market)
                    .distribution(quote.contract, law)?
                    .analytic()?;

                Residual::new(quote, value.price, &value.sensitivities[..N], information.map(|m| m.as_slice()))
            })
            .collect()
    }

    pub fn diffusion(
        &self,
        initial: f64,
        settings: Settings<1>,
        stop: &dyn Cancellation,
    ) -> Result<Calibration<1>, Rejection> {
        self.fit([initial], settings, |[sigma]| Law::Diffusion { sigma }, stop)
    }

    pub fn alternative(
        &self,
        family: Alternative,
        initial: [f64; 2],
        settings: Settings<2>,
        stop: &dyn Cancellation,
    ) -> Result<Calibration<2>, Rejection> {
        if matches!(family, Alternative::Jump(_)) && (settings.bounds[1].lower < 0. || settings.bounds[1].upper >= 1.) {
            return Err(Rejection::Incompatible);
        }

        if let Alternative::Regime(_) = family
            && settings.bounds[0].upper >= settings.bounds[1].lower
        {
            return Err(Rejection::Incompatible);
        }

        self.fit(
            initial,
            settings,
            |[a, b]| match family {
                Alternative::Regime(event) => Law::Regime { event, base: a, high: b },
                Alternative::Jump(event) => Law::Jump { event, sigma: a, loss: b },
            },
            stop,
        )
    }

    fn fit<const N: usize>(
        &self,
        initial: [f64; N],
        settings: Settings<N>,
        model: impl Fn([f64; N]) -> Law,
        stop: &dyn Cancellation,
    ) -> Result<Calibration<N>, Rejection> {
        if self.identity.sample.purpose != Purpose::Training {
            return Err(Rejection::Protected);
        }

        if settings.bounds[0].lower <= 0. {
            return Err(Rejection::Incompatible);
        }

        let fit = settings
            .fit(initial, self.quotes.len(), |&x, i| {
                if stop.cancelled() {
                    return Err(Failure::Cancelled);
                }

                let quote = self.quotes[i];

                let value = quote
                    .market(self.identity.market)
                    .distribution(quote.contract, model(x))?
                    .analytic()?;

                let weight = 1. / quote.half_spread();

                Ok((
                    (value.price - quote.midpoint()) * weight,
                    std::array::from_fn(|j| value.sensitivities[j] * weight),
                ))
            })
            .map_err(Rejection::Solver)?;

        let law = model(fit.parameters);

        let residuals = self
            .score_with(law, fit.inverse_information.as_ref(), stop)
            .map_err(Rejection::Score)?;

        Ok(Calibration {
            identity: self.identity.clone(),
            initial,
            settings,
            law,
            fit,
            residuals,
        })
    }
}

impl Residual {
    fn new<R: AsRef<[f64]>>(quote: Quote, price: f64, g: &[f64], information: Option<&[R]>) -> Result<Self, Failure> {
        let local_scale = information.and_then(|matrix| {
            let mut variance = 0.;

            // Include both off-diagonal terms. Negative cancellation
            // cannot justify a zero sensitivity.
            for (row, &weight) in matrix.iter().zip(g) {
                let product = row.as_ref().iter().zip(g).map(|(a, b)| a * b).sum::<f64>();

                variance = weight.mul_add(product, variance);
            }

            (variance.is_finite() && variance >= 0.).then(|| variance.sqrt())
        });

        let error = price - quote.midpoint();
        let scaled = error / quote.half_spread();

        if !scaled.is_finite() {
            return Err(Failure::NonFinite);
        }

        Ok(Self {
            quote,
            price,
            error,
            scaled,
            inside: (quote.bid..=quote.ask).contains(&price),
            local_scale,
        })
    }
}
