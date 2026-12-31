//! Point-in-time binary prediction. Model discovery never sees the holdout.
//! One population per adapter. Labels and observations have separate clocks.
use millrace_hypotheses::discovery::Threshold;
use serde::{Deserialize, Serialize};

pub mod exposure;
pub mod fit;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Missing {
    Reject,
    Exclude,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub event: u64,
    pub available: u64,
    pub revision: u64,
    pub value: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dataset {
    pub adapter: u32,
    #[serde(default)]
    pub independent_holdout: bool,
    pub vintage: String,
    pub population: String,
    pub predictor: String,
    pub outcome: String,
    pub unit: String,
    pub horizon: u64,
    pub split: u64,
    pub as_of: u64,
    pub missing: Missing,
    pub decisions: Vec<u64>,
    pub features: Vec<Observation>,
    pub labels: Vec<Observation>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Failure {
    Schema,
    Revision(u64),
    Missing(u64),
    Future(u64),
    Empty,
    Dependence,
    Range(u64),
}

#[derive(Debug, Serialize)]
pub struct Joined {
    pub decision: u64,
    pub feature: Observation,
    pub label: Observation,
    pub predicted: bool,
    pub observed: bool,
}

#[derive(Debug, Serialize)]
pub struct Look {
    pub count: usize,
    pub gain: f64,
    pub radius: f64,
}

#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct Score(ScoreEvidence);

impl std::ops::Deref for Score {
    type Target = ScoreEvidence;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Debug, Serialize)]
#[non_exhaustive]
pub struct ScoreEvidence {
    pub looks: Vec<Look>,
    pub training: usize,
    pub null_prediction: bool,
    pub training_vintages: Vec<Observation>,
    pub excluded: Vec<u64>,
    pub holdout: Vec<Joined>,
    pub misses: usize,
    pub null_misses: usize,
    pub family: usize,
    pub gain: f64,
    pub radius: Option<f64>,
    pub effective_sample_size: Option<f64>,
    pub independent_blocks: Option<Vec<u64>>,
    pub split: u64,
    pub as_of: u64,
    pub missing: Missing,
    pub adapter: u32,
    pub beats_null: bool,
    pub refuted: bool,
}

struct Series<'a> {
    rows: Vec<&'a Observation>,
    next: usize,
}

impl<'a> Series<'a> {
    fn new(rows: &'a [Observation]) -> Result<Self, Failure> {
        Self::index(rows.iter().collect())
    }

    fn index(mut v: Vec<&'a Observation>) -> Result<Self, Failure> {
        v.sort_unstable_by_key(|r| (r.event, r.revision));

        for r in &v {
            if r.available < r.event {
                return Err(Failure::Future(r.event));
            }
        }

        for pair in v.windows(2) {
            if pair[0].event == pair[1].event
                && (pair[0].revision == pair[1].revision || pair[0].available > pair[1].available)
            {
                return Err(Failure::Revision(pair[0].event));
            }
        }

        Ok(Self { rows: v, next: 0 })
    }

    // Decisions and fixed-horizon outcomes each advance strictly.
    // Scan each vintage once, including superseded revisions.
    fn at(&mut self, event: u64, as_of: u64) -> Result<Option<Observation>, Failure> {
        let mut selected = None;
        let mut found = false;

        while let Some(&row) = self.rows.get(self.next) {
            if row.event > event {
                break;
            }

            self.next += 1;

            if row.event == event {
                found = true;

                if row.available <= as_of {
                    selected = Some(*row);
                }
            }
        }

        if found && selected.is_none() {
            return Err(Failure::Future(event));
        }

        Ok(selected)
    }
}

impl Dataset {
    /// Compare a preselected proxy with the majority class fitted strictly
    /// before the split. Deltas are bounded in [-1,1]. Assume independent
    /// holdout decisions. Repeated looks must count in the declared family.
    pub fn evaluate(&self, rule: Threshold, domain: &[i64], family: usize, alpha: f64) -> Result<Score, Failure> {
        self.evaluate_with_blocks(rule, domain, family, alpha, None)
    }

    /// The caller predeclares independent groups by their first decision.
    /// Dependence within each group may be arbitrary. Do not select block
    /// boundaries using the losses. Require a complete holdout in this mode.
    pub fn evaluate_with_blocks(
        &self,
        rule: Threshold,
        domain: &[i64],
        family: usize,
        alpha: f64,
        blocks: Option<&[u64]>,
    ) -> Result<Score, Failure> {
        self.evaluate_plan(rule, domain, family, alpha, blocks, &[])
    }

    /// Prespecified cumulative sample counts at a single frozen vintage.
    /// Split the one-sided family error equally over all planned looks.
    pub fn evaluate_plan(
        &self,
        rule: Threshold,
        domain: &[i64],
        family: usize,
        alpha: f64,
        blocks: Option<&[u64]>,
        looks: &[usize],
    ) -> Result<Score, Failure> {
        if !looks.is_empty() {
            let first = self.decisions.partition_point(|&t| t < self.split);
            let held = &self.decisions[first..];

            if self.missing != Missing::Reject
                || (!self.independent_holdout && blocks.is_none())
                || looks[0] == 0
                || looks.last() != Some(&held.len())
                || looks.windows(2).any(|p| p[0] >= p[1])
                || blocks.is_some_and(|starts| {
                    looks.iter().any(|&n| n < held.len() && starts.binary_search(&held[n]).is_err())
                })
            {
                return Err(Failure::Dependence);
            }
        }

        let family = family.checked_mul(looks.len().max(1)).ok_or(Failure::Schema)?;

        if let Some(starts) = blocks {
            let first = self.decisions.partition_point(|&t| t < self.split);

            if self.independent_holdout
                || self.missing != Missing::Reject
                || starts.is_empty()
                || starts.first() != self.decisions.get(first)
                || starts.windows(2).any(|p| p[0] >= p[1])
                || starts.iter().any(|t| self.decisions.binary_search(t).is_err())
            {
                return Err(Failure::Dependence);
            }
        }

        if self.adapter != 1
            || self.split >= self.as_of
            || self.horizon == 0
            || family == 0
            || !(alpha > 0. && alpha < 1.)
            || [
                &self.population,
                &self.predictor,
                &self.outcome,
                &self.vintage,
                &self.unit,
            ]
            .iter()
            .any(|s| s.trim().is_empty())
            || self.decisions.windows(2).any(|p| p[0] >= p[1])
            || domain.is_empty()
            || domain.windows(2).any(|p| p[0] >= p[1])
        {
            return Err(Failure::Schema);
        }

        let mut features = Series::new(&self.features)?;
        let mut labels = Series::new(&self.labels)?;
        let mut train = vec![];
        let mut holdout = vec![];
        let mut excluded = vec![];
        let mut last = None;
        let mut block = 0;
        let mut completed = vec![];
        let mut positive = 0;
        let mut misses = 0;
        let mut null_misses = 0;
        let mut group_size = 0_u64;
        let mut squares = 0_u128;
        let radius_at = |size: f64| (2. * ((family as f64).ln() - alpha.ln()) / size).sqrt();

        for &t in &self.decisions {
            let end = t.checked_add(self.horizon).ok_or(Failure::Range(t))?;
            let training = t < self.split;

            if training && end >= self.split || end > self.as_of {
                return Err(Failure::Future(end));
            }

            if !training {
                let boundary = blocks.is_none_or(|starts| starts.get(block) == Some(&t));

                if boundary && last.is_some_and(|x| x > t) {
                    return Err(Failure::Dependence);
                }

                if boundary {
                    group_size = 0;
                }

                if boundary && blocks.is_some() {
                    block += 1;
                }

                last = Some(end);
            }

            let y = labels.at(
                end,
                if training {
                    self.split - 1
                } else {
                    self.as_of
                },
            )?;

            let x = features.at(t, t)?;

            let (Some(feature), Some(label)) = (x.filter(|r| r.value.is_some()), y.filter(|r| r.value.is_some()))
            else {
                if self.missing == Missing::Reject {
                    return Err(Failure::Missing(t));
                }

                excluded.push(t);
                continue;
            };

            let value = feature.value.unwrap();

            if domain.binary_search(&value).is_err() {
                return Err(Failure::Range(t));
            }

            let observed = match label.value.unwrap() {
                0 => false,
                1 => true,
                _ => return Err(Failure::Range(end)),
            };

            if training {
                positive += usize::from(observed);

                train.push(label)
            } else {
                let predicted = rule.predict(value);

                misses += usize::from(predicted != observed);
                null_misses += usize::from((positive > train.len() / 2) != observed);

                // Increment the sum of squared block sizes in constant time.
                squares += 2 * u128::from(group_size) + 1;
                group_size += 1;
                holdout.push(Joined { decision: t, feature, label, predicted, observed });

                if looks.get(completed.len()) == Some(&holdout.len()) {
                    let n = holdout.len() as f64;
                    let gain = (null_misses as f64 - misses as f64) / n;
                    let radius = radius_at(n * n / squares as f64);

                    completed.push(Look { count: holdout.len(), gain, radius });

                    if gain > radius {
                        break;
                    }
                }
            }
        }

        if train.is_empty() || holdout.is_empty() {
            return Err(Failure::Empty);
        }

        let null_prediction = positive > train.len() / 2;
        let n = holdout.len() as f64;
        let gain = (null_misses as f64 - misses as f64) / n;
        let effective_sample_size = (blocks.is_some() || self.independent_holdout).then_some(n * n / squares as f64);
        let radius = effective_sample_size.map(radius_at);

        Ok(Score(ScoreEvidence {
            looks: completed,
            training: train.len(),
            training_vintages: train,
            null_prediction,
            excluded,
            holdout,
            misses,
            null_misses,
            family,
            gain,
            radius,
            effective_sample_size,
            independent_blocks: blocks.map(|starts| starts[..block].to_vec()),
            split: self.split,
            as_of: self.as_of,
            missing: self.missing,
            adapter: self.adapter,
            beats_null: radius.is_some_and(|r| gain > r),
            refuted: misses > 0,
        }))
    }
}

/// A failed exact prediction and a gain over the training baseline are
/// independent claims. Dependent rows alone support no confidence bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Improvement {
    Supported,
    Insufficient,
    DescriptiveOnly,
}

impl Score {
    /// Downgrade the entire inferential record if disclosure cannot be established.
    pub fn descriptive(mut self) -> Self {
        self.0.looks.clear();
        self.0.radius = None;
        self.0.beats_null = false;

        self
    }

    pub fn improvement(&self) -> Improvement {
        match (self.radius, self.beats_null) {
            (None, _) => Improvement::DescriptiveOnly,
            (Some(_), true) => Improvement::Supported,
            _ => Improvement::Insufficient,
        }
    }

    pub fn first_miss(&self) -> Option<&Joined> {
        self.holdout.iter().find(|r| r.observed != r.predicted)
    }
}
