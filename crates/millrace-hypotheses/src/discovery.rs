//! Discrete threshold mechanisms from a selected input/output edge.
//! Plan hints change exploration order only. Re-evaluate the exact partition.
mod checkpoint;

use millrace_base::Cancellation;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Threshold {
    pub cut: i64,
    pub high: bool,
}

impl Threshold {
    pub fn predict(self, x: i64) -> bool {
        (x >= self.cut) == self.high
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Candidate {
    pub mechanism: Threshold,
    pub errors: usize,
    pub witness: Option<(i64, bool)>,
    pub hint: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Empty,
    Duplicate,
    Limit,
}

/// Search a finite slice of a potentially growing proposal stream. No
/// validation outcomes or empirical rows enter the generation interface.
pub struct Discovery {
    points: Vec<(i64, bool)>,
    positives: Vec<usize>,
    negatives: Vec<usize>,
    seen: BTreeSet<Threshold>,
    previous_hint: Option<Threshold>,
    cursor: usize,
    limit: usize,
    proposals: Vec<Candidate>,
    duplicates: usize,
}

impl Discovery {
    pub fn new(mut points: Vec<(i64, bool)>, limit: usize) -> Result<Self, Fault> {
        if points.len() < 2 || limit == 0 {
            return Err(Fault::Empty);
        }

        points.sort_unstable_by_key(|x| x.0);

        if points.windows(2).any(|p| p[0].0 == p[1].0) {
            return Err(Fault::Duplicate);
        }

        let (positives, negatives) = (0..points.len()).partition(|&i| points[i].1);

        Ok(Self {
            points,
            positives,
            negatives,
            seen: BTreeSet::new(),
            previous_hint: None,
            cursor: 0,
            limit,
            proposals: vec![],
            duplicates: 0,
        })
    }

    fn propose(&mut self, mechanism: Threshold, hint: bool) -> Result<(), Fault> {
        // Domain enumeration is sorted and unique. Only hints need a set.
        let generated = hint
            && self
                .points
                .binary_search_by_key(&mechanism.cut, |p| p.0)
                .is_ok_and(|i| i * 2 + usize::from(!mechanism.high) < self.cursor);

        if generated || self.seen.contains(&mechanism) {
            self.duplicates += 1;

            return Ok(());
        }

        if self.proposals.len() == self.limit {
            return Err(Fault::Limit);
        }

        if hint {
            self.seen.insert(mechanism);
        }

        let (above, below) = if mechanism.high {
            (&self.positives, &self.negatives)
        } else {
            (&self.negatives, &self.positives)
        };

        let wrong_low = above.partition_point(|&i| self.points[i].0 < mechanism.cut);
        let split = below.partition_point(|&i| self.points[i].0 < mechanism.cut);
        let errors = wrong_low + below.len() - split;

        let witness = if wrong_low > 0 {
            Some(self.points[above[0]])
        } else {
            below.get(split).map(|&i| self.points[i])
        };

        self.proposals.push(Candidate { mechanism, errors, witness, hint });

        Ok(())
    }

    pub fn hint(&mut self, t: Threshold) -> Result<(), Fault> {
        if self.previous_hint == Some(t) {
            self.duplicates += 1;

            return Ok(());
        }

        self.propose(t, true)?;
        self.previous_hint = Some(t);

        Ok(())
    }

    pub fn attempts(&self) -> &[Candidate] {
        &self.proposals
    }

    pub fn duplicates(&self) -> usize {
        self.duplicates
    }

    pub fn complete(&self) -> bool {
        self.cursor / 2 == self.points.len()
    }

    pub fn advance(&mut self, steps: usize, token: &dyn Cancellation) -> Result<(), Fault> {
        for _ in 0..steps {
            if self.complete() || token.cancelled() {
                break;
            }

            let t = Threshold {
                cut: self.points[self.cursor / 2].0,
                high: self.cursor.is_multiple_of(2),
            };

            self.propose(t, false)?;
            self.cursor += 1;
        }

        Ok(())
    }

    pub fn into_ranked(mut self) -> Vec<Candidate> {
        self.proposals.sort_unstable_by_key(|c| (c.errors, c.mechanism));

        self.proposals
    }

    pub fn ranked(&self) -> Vec<Candidate> {
        let mut v = self.proposals.clone();

        v.sort_unstable_by_key(|c| (c.errors, c.mechanism));

        v
    }
}
