//! Chronological evaluation of a frozen historical estimator. Schedules
//! are inputs. Eligibility of future labels cannot choose forecast dates.
use crate::estimation::{Error, Historical, Projection, ResultSet, Sample};
use millrace_base::Cancellation;
use millrace_core::ColumnId;
use millrace_data::{Access, Fact, Observation, Snapshot, Time};
use millrace_model_ir::data::Purpose;
use millrace_numerics::statistics::{Failure, log_returns::log_ratio};
use millrace_symbols::{ScalarValue, Type};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Horizon {
    pub anchor: u64,
    pub decision: Time,
    pub target: u64,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub training: Sample,
    pub outcomes: Range<u64>,
    pub purpose: Purpose,
    pub scored_at: Time,
    pub schedule: Vec<Horizon>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prediction {
    pub anchor: Fact,
    pub available: Time,
    pub seconds: f64,
    pub expected_log_return: f64,
    pub process_error: f64,
    pub drift_error: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Score {
    pub outcome: Fact,
    pub available: Time,
    pub observed: f64,
    pub squared_error: f64,
    pub persistence_error: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Case {
    pub horizon: Horizon,
    pub prediction: Option<Prediction>,
    pub score: Option<Score>,
}

#[derive(Debug)]
pub struct Report {
    /// Empty for a frozen law. Otherwise one independently prepared fit
    /// per validation horizon in schedule order.
    pub folds: Vec<Fold>,
    pub estimate: ResultSet<Historical>,
    pub cases: Vec<Case>,
    pub purpose: Purpose,
    pub outcomes: Range<u64>,
    pub scored_at: Time,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Refit {
    /// Trailing width in source ticks. None expands from training start.
    pub width: Option<u64>,
    /// Leave this many ticks between the last allowed price and the anchor.
    pub gap: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fold {
    pub window: Range<u64>,
    pub known_at: Time,
    pub fit: millrace_numerics::statistics::log_returns::LogFit,
}

impl Refit {
    fn sample(self, plan: &Plan, h: Horizon) -> Result<Sample, Error> {
        if plan.purpose != Purpose::Validation || plan.training.window.end != plan.outcomes.start {
            return Err(Error::Protected);
        }

        let end = h
            .anchor
            .checked_sub(self.gap)
            .and_then(|n| n.checked_add(1))
            .ok_or(Error::Alignment)?;

        let start = plan
            .training
            .window
            .start
            .max(self.width.map_or(0, |width| end.saturating_sub(width)));

        if start >= end {
            return Err(Error::Alignment);
        }

        Ok(Sample {
            window: start..end,
            known_at: h.decision,
            ..plan.training.clone()
        })
    }
}

struct Reader<'a> {
    snapshot: &'a Snapshot,
    access: &'a dyn Access,
    column: ColumnId,
    ty: &'a Type,
    entity: u64,
}

impl Reader<'_> {
    fn at(&self, event: u64, as_of: Time) -> Result<Option<Observation<'_>>, Error> {
        let view = self.snapshot.view(as_of, self.access);
        let mut rows = view.window(self.entity, event, event.checked_add(1).ok_or(Error::Alignment)?)?;
        let row = rows.next();

        if rows.next().is_some() {
            return Err(Error::Alignment);
        }

        Ok(row)
    }

    fn price(&self, row: Observation<'_>) -> Result<i64, Error> {
        // One source column has a single fixed storage denominator.
        let v = match row.value(self.column, self.ty)? {
            Some(ScalarValue::Integer(v)) => v,
            Some(ScalarValue::Ratio { numerator, .. }) => numerator,
            _ => return Err(Error::Invalid(row.fact().key)),
        };

        if v <= 0 {
            return Err(Error::Invalid(row.fact().key));
        }

        Ok(v)
    }
}

impl Plan {
    fn validate(&self) -> Result<(), Error> {
        if self.training.purpose != Purpose::Training
            || self.purpose == Purpose::Training
            || self.outcomes.start < self.training.window.end
            || self.schedule.is_empty()
        {
            return Err(Error::Protected);
        }

        let mut previous = None;

        for &h in &self.schedule {
            if h.anchor > h.decision.tick
                || h.decision.tick >= h.target
                || !self.outcomes.contains(&h.target)
                || h.decision < self.training.known_at
                || h.decision > self.scored_at
                || previous.is_some_and(|t| t > h.anchor)
                || !(self.training.window.contains(&h.anchor) || self.outcomes.contains(&h.anchor))
            {
                return Err(Error::Alignment);
            }

            previous = Some(h.target);
        }

        Ok(())
    }

    pub fn run(
        &self,
        snapshot: &Snapshot,
        access: &dyn Access,
        column: ColumnId,
        limit: usize,
        stop: &dyn Cancellation,
    ) -> Result<Report, Error> {
        self.evaluate(&mut Projection::physical(snapshot, access, column), None, limit, stop)
    }

    /// Refit only on completed history in a declared validation exercise.
    /// The budget covers the seed fit and all fold membership together.
    pub fn walk_forward(
        &self,
        snapshot: &Snapshot,
        access: &dyn Access,
        column: ColumnId,
        refit: Refit,
        limit: usize,
        stop: &dyn Cancellation,
    ) -> Result<Report, Error> {
        self.evaluate(&mut Projection::physical(snapshot, access, column), Some(refit), limit, stop)
    }

    pub fn evaluate(
        &self,
        input: &mut Projection<'_>,
        refit: Option<Refit>,
        limit: usize,
        stop: &dyn Cancellation,
    ) -> Result<Report, Error> {
        if self.schedule.len() > limit {
            return Err(Error::Limit);
        }

        self.validate()?;

        let mut folds = Vec::new();

        if let Some(policy) = refit {
            for &horizon in &self.schedule {
                policy.sample(self, horizon)?;
            }

            folds.try_reserve_exact(self.schedule.len()).map_err(|_| Error::Limit)?;
        }

        let snapshot = input.snapshot;
        let column = input.column;
        let access = input.access;
        let estimate = self.training.project(input, limit, stop)?.log_returns()?;

        let reader = Reader {
            snapshot,
            access,
            column,
            ty: snapshot.ty(column)?,
            entity: self.training.entity,
        };

        let mut remaining = limit.checked_sub(estimate.evaluations).ok_or(Error::Limit)?;
        let tick = self.training.tick_seconds;
        let scale = tick.numerator() as f64 / tick.denominator() as f64;
        let mut cases = Vec::new();

        cases.try_reserve_exact(self.schedule.len()).map_err(|_| Error::Limit)?;

        for &horizon in &self.schedule {
            if stop.cancelled() {
                return Err(Error::Cancelled);
            }

            let fit = if let Some(policy) = refit {
                let sample = policy.sample(self, horizon)?;
                let fold = sample.project(input, remaining, stop)?.log_returns()?;

                remaining = remaining.checked_sub(fold.evaluations).ok_or(Error::Limit)?;

                let fit = fold.result.fit;

                folds.push(Fold {
                    window: sample.window,
                    known_at: sample.known_at,
                    fit,
                });

                fit
            } else {
                estimate.result.fit
            };

            let mut case = Case { horizon, prediction: None, score: None };

            let Some(anchor) = reader.at(horizon.anchor, horizon.decision)? else {
                cases.push(case);
                continue;
            };

            // Reject a label known before prediction even if the scoring
            // vintage contains a more recent correction of that label.
            if reader.at(horizon.target, horizon.decision)?.is_some() {
                return Err(Error::Protected);
            }

            input.validate(anchor)?;

            let initial = reader.price(anchor)?;
            let seconds = (horizon.target - horizon.anchor) as f64 * scale;
            let expected_log_return = fit.drift * seconds;
            let process_error = fit.volatility * seconds.sqrt();
            let drift_error = fit.variance[0].sqrt() * seconds;

            if ![seconds, expected_log_return, process_error, drift_error]
                .iter()
                .all(|v| v.is_finite())
            {
                return Err(Failure::NonFinite.into());
            }

            case.prediction = Some(Prediction {
                anchor: anchor.fact(),
                available: anchor.available(),
                seconds,
                expected_log_return,
                process_error,
                drift_error,
            });

            // Do not query unreached outcomes or let corrections to the
            // starting price rewrite a prediction at the scoring vintage.
            if horizon.target <= self.scored_at.tick
                && let Some(label) = reader.at(horizon.target, self.scored_at)?
            {
                if label.available() <= horizon.decision {
                    return Err(Error::Protected);
                }

                input.validate(label)?;

                let observed = log_ratio(initial, reader.price(label)?)?;
                let squared_error = (observed - expected_log_return).powi(2);

                if !squared_error.is_finite() {
                    return Err(Failure::NonFinite.into());
                }

                case.score = Some(Score {
                    outcome: label.fact(),
                    available: label.available(),
                    observed,
                    squared_error,
                    persistence_error: observed * observed,
                });
            }

            cases.push(case);
        }

        Ok(Report {
            folds,
            estimate,
            cases,
            purpose: self.purpose,
            outcomes: self.outcomes.clone(),
            scored_at: self.scored_at,
        })
    }
}

#[derive(Default, Debug)]
pub struct Summary {
    pub missing_anchor: usize,
    pub missing_outcome: usize,
    pub scored: usize,
    pub misses: usize,
    pub mean_squared_error: Option<f64>,
    pub persistence_mean_squared_error: Option<f64>,
}

impl Report {
    /// A paired descriptive comparison. No independence or significance
    /// claim is inferred from non-overlapping economic intervals.
    pub fn summary(&self) -> Summary {
        let mut summary = Summary::default();

        for case in &self.cases {
            if let Some(score) = case.score {
                summary.scored += 1;
                summary.misses += usize::from(score.squared_error > score.persistence_error);

                let n = summary.scored as f64;

                let update = |mean: &mut Option<f64>, loss: f64| {
                    let m = mean.get_or_insert(loss);

                    *m += (loss - *m) / n;
                };

                update(&mut summary.mean_squared_error, score.squared_error);
                update(&mut summary.persistence_mean_squared_error, score.persistence_error);
            } else if case.prediction.is_some() {
                summary.missing_outcome += 1;
            } else {
                summary.missing_anchor += 1;
            }
        }

        summary
    }
}
