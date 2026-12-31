//! Evidence for the first paired realisation. Delivery ids join a send
//! to its recipient only within a run. They never align arms.
use super::runner::Runner;
use millrace_accounting::institutions::Receipt;
use millrace_diagnostics::dynamics::{Failure, Fault};
use millrace_markets::Decision;
use millrace_runtime::dynamics::Outcome;
use millrace_symbols::dynamics::Time;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Service(Receipt),
    Payment {
        from: usize,
        to: usize,
        amount: i64,
        accepted: bool,
    },
    Settlement,
    Fill,
    Deferred,
    Market(Decision),
    Solution {
        problem: usize,
        values: Vec<i64>,
        fallback: bool,
    },
}

#[derive(Serialize, Clone)]
pub struct Parent {
    pub at: Time,
    pub route: String,
    pub delivery: u64,
}

#[derive(Serialize, Clone)]
pub struct Fact {
    pub action: Action,
    pub delivery: u64,
    pub parent: Option<Parent>,
}

#[derive(Serialize)]
pub struct Difference {
    pub at: Time,
    pub route: String,
    pub ordinal: usize,
    pub baseline: Option<Fact>,
    pub alternative: Option<Fact>,
}

#[derive(Serialize)]
pub struct Explanation {
    pub replicate: u64,
    pub differences: Vec<Difference>,
}

#[derive(Default)]
pub(super) struct Side {
    pending: HashMap<u64, Parent>,
    decisions: BTreeMap<String, Vec<Fact>>,
}

impl Side {
    pub fn capture(&mut self, runner: Option<&Runner>) -> Result<(), Failure> {
        self.decisions.clear();

        let Some(r) = runner else {
            return Ok(());
        };

        let batch = &r.batch;

        for row in batch.records() {
            let route = || r.run.plan().route_name(row.route).into_owned();

            let action = match row.outcome {
                Outcome::Queued(id) | Outcome::Routed { delivery: id, .. } => {
                    self.pending
                        .insert(id, Parent { at: row.at, route: route(), delivery: row.delivery });

                    continue;
                }
                Outcome::Cancelled(id) => {
                    self.pending.remove(&id);
                    continue;
                }
                Outcome::Payment { from, to, amount, accepted } => Action::Payment { from, to, amount, accepted },
                Outcome::Market(i) => match &batch.event(i).ok_or(Fault::Missing)?.decision {
                    Decision::Institution(receipt) => Action::Service(*receipt),
                    Decision::Settled(_) => Action::Settlement,
                    Decision::Fill(_) => Action::Fill,
                    Decision::Deferred(_) => Action::Deferred,
                    Decision::Solution { problem, values, fallback, .. } => Action::Solution {
                        problem: *problem,
                        values: batch.solution(values.clone()).ok_or(Fault::Missing)?.to_vec(),
                        fallback: *fallback,
                    },
                    other => Action::Market(other.clone()),
                },
                _ => continue,
            };

            self.decisions.entry(route()).or_default().push(Fact {
                action,
                delivery: row.delivery,
                parent: self.pending.get(&row.delivery).cloned(),
            });
        }

        for row in batch.records() {
            if matches!(row.outcome, Outcome::Delivery) {
                self.pending.remove(&row.delivery);
            }
        }

        Ok(())
    }
}

impl Explanation {
    pub(super) fn full(&self) -> bool {
        self.differences.len() >= 8
    }

    pub(super) fn compare(&mut self, at: Time, a: &Side, b: &Side) {
        let keys = a
            .decisions
            .keys()
            .chain(b.decisions.keys().filter(|k| !a.decisions.contains_key(*k)));

        for key in keys {
            let get = |side: &Side| side.decisions.get(key).map_or(0, Vec::len);

            for ordinal in 0..get(a).max(get(b)) {
                let x = a.decisions.get(key).and_then(|v| v.get(ordinal));
                let y = b.decisions.get(key).and_then(|v| v.get(ordinal));

                if x.map(|f| &f.action) != y.map(|f| &f.action) {
                    self.differences.push(Difference {
                        at,
                        route: key.clone(),
                        ordinal,
                        baseline: x.cloned(),
                        alternative: y.cloned(),
                    });

                    if self.full() {
                        return;
                    }
                }
            }
        }
    }
}
