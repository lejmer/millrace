//! Exact finite-domain clearing. Only a complete feasible vector can leave this module.
use millrace_symbols::market::{JointProblem, Relation, Selection};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolveError {
    Infeasible,
    Ambiguous,
    Budget,
    Overflow,
}

#[derive(Default)]
pub struct Search {
    candidate: Vec<i64>,
    answer: Vec<i64>,
    pub visited: u64,
    pub used_fallback: bool,
}

/// Check the interval hull of each constraint after fixing a prefix.
fn possible(p: &JointProblem, prefix: &[i64]) -> Result<bool, SolveError> {
    for row in &p.constraints {
        let (mut lo, mut hi) = (0i128, 0i128);

        for &(i, c) in &row.terms {
            let i = i as usize;
            let v = &p.variables[i];
            let a = i128::from(*prefix.get(i).unwrap_or(&v.lower)) * i128::from(c);
            let b = i128::from(*prefix.get(i).unwrap_or(&v.upper)) * i128::from(c);

            lo = lo.checked_add(a.min(b)).ok_or(SolveError::Overflow)?;
            hi = hi.checked_add(a.max(b)).ok_or(SolveError::Overflow)?;
        }

        let rhs = i128::from(row.rhs);

        if (row.relation != Relation::AtLeast && lo > rhs) || (row.relation != Relation::AtMost && hi < rhs) {
            return Ok(false);
        }
    }

    Ok(true)
}

pub fn feasible(p: &JointProblem, values: &[i64]) -> bool {
    values.len() == p.variables.len()
        && values.iter().zip(&p.variables).all(|(&x, v)| {
            x >= v.lower && x <= v.upper && (i128::from(x) - i128::from(v.lower)) % i128::from(v.step) == 0
        })
        && possible(p, values) == Ok(true)
}

impl Search {
    /// The validator ensures each endpoint belongs to the grid.
    pub fn solve(&mut self, p: &JointProblem) -> Result<&[i64], SolveError> {
        self.visited = 0;
        self.used_fallback = false;
        self.candidate.clear();
        self.answer.clear();

        match self.search(p) {
            Err(SolveError::Budget) if p.selection == Selection::Any && p.fallback.is_some() => {
                let alternative = p.fallback.as_deref().unwrap();

                if !feasible(p, alternative) {
                    return Err(SolveError::Infeasible);
                }

                self.used_fallback = true;
                self.answer.extend_from_slice(alternative);

                Ok(&self.answer)
            }
            Err(e) => Err(e),
            Ok(_) if self.answer.is_empty() => Err(SolveError::Infeasible),
            Ok(_) => Ok(&self.answer),
        }
    }

    fn search(&mut self, p: &JointProblem) -> Result<(), SolveError> {
        let descending = p.selection == Selection::LexicographicMax;

        // The current prefix is also the DFS stack. Visit a prefix exactly
        // once, including the root and any pruned or complete assignments.
        loop {
            if self.visited == p.budget {
                return Err(SolveError::Budget);
            }

            self.visited += 1;

            if possible(p, &self.candidate)? {
                if let Some(v) = p.variables.get(self.candidate.len()) {
                    self.candidate.push(if descending {
                        v.upper
                    } else {
                        v.lower
                    });

                    continue;
                }

                if !self.answer.is_empty() {
                    return Err(SolveError::Ambiguous);
                }

                self.answer.extend_from_slice(&self.candidate);

                if p.selection != Selection::Unique {
                    return Ok(());
                }
            }

            // Advance the deepest variable with an unexplored sibling.
            loop {
                let Some(x) = self.candidate.pop() else {
                    return Ok(());
                };

                let v = &p.variables[self.candidate.len()];

                let (last, step) = if descending {
                    (v.lower, -v.step)
                } else {
                    (v.upper, v.step)
                };

                if x != last {
                    self.candidate.push(x.checked_add(step).ok_or(SolveError::Overflow)?);
                    break;
                }
            }
        }
    }
}
