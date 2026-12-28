//! Historical estimation over pinned, point-in-time input. Only the
//! prepared projection crosses into a numerical procedure.
mod projection;

use millrace_base::Cancellation;
use millrace_core::ColumnId;
use millrace_data::{Access, Error as DataError, Key, Snapshot, Time};
use millrace_model_ir::data::Purpose;
use millrace_numerics::{
    Rational,
    statistics::{
        self, Estimate, Failure, Fit,
        log_returns::{self, LogFit},
    },
};
use millrace_symbols::{Domain, Measure, ScalarValue, Type};
pub use projection::Projection;
use std::ops::Range;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Sample {
    pub entity: u64,
    pub window: Range<u64>,
    pub known_at: Time,
    pub purpose: Purpose,
    /// Pinned identity of the observer, eligibility and adjustment policy.
    pub policy: [u8; 32],
    pub tick_seconds: Rational,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Identity {
    pub snapshot: [u8; 32],
    pub selection: Sample,
    pub column: ColumnId,
    pub ty: Type,
}

#[derive(Debug)]
pub enum Error {
    Data(DataError),
    Contract(millrace_diagnostics::Issue),
    Invalid(Key),
    NonNumeric(ColumnId),
    Alignment,
    Protected,
    Limit,
    Cancelled,
    Numerical(Failure),
}

impl From<DataError> for Error {
    fn from(e: DataError) -> Self {
        Self::Data(e)
    }
}

impl From<Failure> for Error {
    fn from(e: Failure) -> Self {
        Self::Numerical(e)
    }
}

/// Exactly one ordered value per observation time. No row objects, strings
/// or per-value unit descriptors survive projection.
pub struct Series {
    identity: Identity,
    coefficients: Vec<(u64, i64)>,
    denominator: i64,
}

impl Sample {
    /// Repeat the exact projection for streaming membership evidence.
    pub fn observations<'a>(
        &self,
        snapshot: &'a Snapshot,
        access: &'a dyn Access,
    ) -> Result<impl Iterator<Item = millrace_data::Observation<'a>> + use<'a>, Error> {
        if self.purpose != Purpose::Training {
            return Err(Error::Protected);
        }

        if self.window.is_empty() || self.tick_seconds.numerator() <= 0 {
            return Err(Error::Alignment);
        }

        // Even a preannounced observation cannot become a realised return
        // before the event. Also avoid consulting its delivery policy.
        let end = self.window.end.min(self.known_at.tick.saturating_add(1));
        let view = snapshot.view(self.known_at, access);

        Ok(view.window(self.entity, self.window.start.min(end), end)?)
    }

    pub fn prepare(
        &self,
        snapshot: &Snapshot,
        access: &dyn Access,
        column: ColumnId,
        limit: usize,
        stop: &dyn Cancellation,
    ) -> Result<Series, Error> {
        self.project(&mut Projection::physical(snapshot, access, column), limit, stop)
    }

    pub fn project(&self, input: &mut Projection<'_>, limit: usize, stop: &dyn Cancellation) -> Result<Series, Error> {
        let snapshot = input.snapshot;
        let column = input.column;
        let rows = self.observations(snapshot, input.access)?;

        if stop.cancelled() {
            return Err(Error::Cancelled);
        }

        let ty = snapshot.ty(column)?;

        if !matches!(ty, Type::Number(Domain::Int | Domain::Rational, _)) {
            return Err(Error::NonNumeric(column));
        }

        let mut coefficients = vec![];
        let mut denominator = 1;

        for row in rows {
            if stop.cancelled() {
                return Err(Error::Cancelled);
            }

            if coefficients.len() == limit {
                return Err(Error::Limit);
            }

            let key = row.fact().key;

            if coefficients.last().is_some_and(|&(t, _)| t >= key.event) {
                return Err(Error::Invalid(key));
            }

            input.validate(row)?;

            let raw = match row.value(column, ty)? {
                Some(ScalarValue::Integer(i)) => i,
                Some(ScalarValue::Ratio { numerator, denominator: d }) => {
                    denominator = d;

                    numerator
                }
                _ => return Err(Error::Invalid(key)),
            };

            if coefficients.len() == coefficients.capacity() {
                coefficients
                    .try_reserve_exact((limit - coefficients.len()).min(coefficients.len().max(64)))
                    .map_err(|_| Error::Limit)?;
            }

            coefficients.push((key.event, raw));
        }

        Ok(Series {
            identity: Identity {
                snapshot: snapshot.fingerprint(),
                selection: self.clone(),
                column,
                ty: ty.clone(),
            },
            coefficients,
            denominator,
        })
    }
}

#[derive(Debug)]
pub struct ResultSet<T> {
    pub source: Identity,
    pub method: &'static str,
    pub evaluations: usize,
    pub result: T,
}

#[derive(Debug)]
pub struct Regression {
    pub predictor: Identity,
    pub slope_unit: Measure,
    pub fit: Fit,
}

#[derive(Debug)]
pub struct Historical {
    pub drift_type: Type,
    pub volatility_type: Type,
    pub fit: LogFit,
}

impl Series {
    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    /// Reusable exact storage values for model-specific objectives.
    pub fn points(&self) -> impl ExactSizeIterator<Item = (u64, Rational)> + '_ {
        self.coefficients
            .iter()
            .map(|&(t, n)| (t, Rational::new(n, self.denominator).expect("positive column denominator")))
    }

    fn offset(&self) -> f64 {
        self.coefficients.first().map_or(0.0, |p| p.1 as f64 / self.denominator as f64)
    }

    fn centered(&self, i: usize) -> f64 {
        (i128::from(self.coefficients[i].1) - i128::from(self.coefficients[0].1)) as f64 / self.denominator as f64
    }

    fn report<T>(&self, method: &'static str, result: T) -> ResultSet<T> {
        ResultSet {
            source: self.identity.clone(),
            method,
            evaluations: self.coefficients.len(),
            result,
        }
    }

    /// Arithmetic mean and its standard error under independent sampling.
    pub fn mean(&self) -> Result<ResultSet<Estimate>, Error> {
        let mut result = statistics::monte_carlo(self.coefficients.len(), |i| Ok(self.centered(i)))?;

        result.value += self.offset();

        Ok(self.report("historical.mean.1", result))
    }

    /// Paired OLS in storage units with explicit slope bounds. Align by
    /// eligible event and reject differing policy, vintage and membership.
    pub fn regress(&self, x: &Self, bounds: [f64; 2]) -> Result<ResultSet<Regression>, Error> {
        if self.identity.selection != x.identity.selection
            || self.identity.snapshot != x.identity.snapshot
            || self.coefficients.len() != x.coefficients.len()
        {
            return Err(Error::Alignment);
        }

        let (Type::Number(_, uy), Type::Number(_, ux)) = (&self.identity.ty, &x.identity.ty) else {
            return Err(Error::Alignment);
        };

        let slope_unit = uy.quotient(ux, 1).ok_or(Error::Alignment)?;

        if self.coefficients.iter().zip(&x.coefficients).any(|(a, b)| a.0 != b.0) {
            return Err(Error::Alignment);
        }

        let pairs = (0..self.coefficients.len()).map(|i| (x.centered(i), self.centered(i)));
        let mut fit = statistics::calibrate_pairs(pairs, bounds)?;

        fit.intercept += (-fit.slope).mul_add(x.offset(), self.offset());

        if !fit.intercept.is_finite() {
            return Err(Failure::NonFinite.into());
        }

        Ok(self.report(
            "historical.ols.1",
            Regression { predictor: x.identity.clone(), slope_unit, fit },
        ))
    }

    /// Recompute innovations lazily from the same exact, ordered projection.
    /// No O(n) residual buffer is required for streaming table export.
    pub fn innovations(
        &self,
        estimate: &ResultSet<Historical>,
    ) -> Result<impl ExactSizeIterator<Item = Result<log_returns::Innovation, Failure>> + '_, Error> {
        if self.identity != estimate.source {
            return Err(Error::Alignment);
        }

        let tick = self.identity.selection.tick_seconds;
        let fit = estimate.result.fit;

        Ok(self
            .coefficients
            .windows(2)
            .map(move |pair| fit.innovation(pair[0], pair[1], tick)))
    }

    pub fn log_returns(&self) -> Result<ResultSet<Historical>, Error> {
        let fit = log_returns::fit(&self.coefficients, self.identity.selection.tick_seconds)?;

        let Type::Number(_, seconds) = Type::duration() else {
            unreachable!()
        };

        let volatility = Measure::default()
            .quotient(&seconds, Rational::new(1, 2).unwrap())
            .ok_or(Error::Alignment)?;

        Ok(self.report(
            "historical.gaussian-log-increments.1",
            Historical {
                drift_type: Type::rate(),
                volatility_type: Type::Number(Domain::Real, volatility),
                fit,
            },
        ))
    }
}

impl Series {
    /// Each point is measured from the declared left edge, independently
    /// of missing days or the first retained observation.
    pub fn objective(
        &self,
        settings: statistics::Settings,
        stop: &dyn Cancellation,
        mut loss: impl FnMut(f64, Rational, Rational) -> Result<f64, Failure>,
    ) -> Result<ResultSet<statistics::Minimum>, Error> {
        let selection = &self.identity.selection;

        let minimum = statistics::fit_scalar(settings, self.coefficients.len(), |trial, index| {
            if stop.cancelled() {
                return Err(Failure::Cancelled);
            }

            let (tick, n) = self.coefficients[index];

            let delta = i64::try_from(tick - selection.window.start).map_err(|_| Failure::Resolution)?;

            let elapsed = selection
                .tick_seconds
                .checked_mul(delta.into())
                .map_err(|_| Failure::Resolution)?;

            let observed = Rational::new(n, self.denominator).map_err(|_| Failure::Resolution)?;

            loss(trial, observed, elapsed)
        })?;

        Ok(ResultSet {
            source: self.identity.clone(),
            method: "historical.scalar_golden.1",
            evaluations: minimum.evaluations,
            result: minimum,
        })
    }
}
