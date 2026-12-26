//! Evaluate each active output once against the frozen entry snapshot.
//! Reduction happens before queuing. No proposal can update a ledger.
use super::super::{Outcome, Record, Snapshot, occurrence, view::View};
use millrace_diagnostics::dynamics::Fault;
use millrace_execution_ir::network::{NetworkPlan, ResponsePlan};
use millrace_expression_ir::dynamics::ReadIr;
use millrace_symbols::{
    dynamics::{Delivery, Kind, Payload, Time, Value},
    network::Multiplicity,
};
use std::collections::{HashMap, hash_map::Entry};

#[derive(Default)]
pub(in crate::dynamics) struct Dispatch {
    sources: Vec<usize>,
    proposals: Vec<Proposal>,
    totals: HashMap<u32, i128>,
}

struct Proposal {
    parent: usize,
    target: u64,
    link: u64,
    cause: u64,
    role: u32,
    at: Time,
    value: Value,
}

fn units(x: Value) -> Result<i64, Fault> {
    match x {
        Value::Int(n) | Value::Money { minor: n, .. } | Value::Shares { units: n, .. } => Ok(n),
        _ => Err(Fault::Type),
    }
}

fn quantity(kind: Kind, n: i128) -> Result<Value, Fault> {
    let n = i64::try_from(n).map_err(|_| Fault::Numerical)?;

    Ok(match kind {
        Kind::Int => Value::Int(n),
        Kind::Money(unit) => Value::Money { unit, minor: n },
        Kind::Shares(asset) => Value::Shares { asset, units: n },
        _ => return Err(Fault::Type),
    })
}

fn respond(
    policy: &ResponsePlan,
    kind: Kind,
    x: Value,
    draw: impl FnOnce() -> Result<f64, Fault>,
) -> Result<Value, Fault> {
    match policy {
        ResponsePlan::Pass => Ok(x),
        ResponsePlan::Constant(value) => Ok(*value),
        ResponsePlan::Threshold { minimum, below, otherwise } => Ok(if units(x)? < *minimum {
            *below
        } else {
            *otherwise
        }),
        ResponsePlan::Multiply(multiplier) => quantity(kind, i128::from(units(x)?) * i128::from(*multiplier)),
        ResponsePlan::Population(bands) => {
            let signal = units(x)?;
            let count = bands.partition_point(|b| b.minimum <= signal);

            let sum = if count == 0 {
                0
            } else {
                bands[count - 1].total
            };

            quantity(kind, sum)
        }
        ResponsePlan::Lottery { probability, success, failure } => Ok(if draw()? < *probability {
            *success
        } else {
            *failure
        }),
    }
}

impl Dispatch {
    pub fn clear(&mut self) {
        self.proposals.clear();
        self.totals.clear();
    }

    pub fn publish(
        &mut self,
        p: &NetworkPlan,
        view: &View<'_>,
        results: &[Option<Value>],
        parent: usize,
        records: &mut Vec<Record>,
    ) -> Result<(), Fault> {
        let index = &view.data.network.as_ref().unwrap().index;
        let e = view.event;

        self.sources.clear();
        self.sources.extend(index.publishers(e.route));
        self.sources.sort_unstable_by_key(|&i| p.roles[i].key);

        for &i in &self.sources {
            let role = p.roles[i];
            let binding = p.bindings[i].unwrap();
            let output = p.definitions[role.definition as usize].output.unwrap();
            let at = e.at.after(output.delay).ok_or(Fault::InvalidTime)?;

            let mut cause = None;
            let x = view.read(binding.argument, results)?;

            let value = respond(&p.responses[output.policy as usize], output.port.kind, x, || {
                let driver = binding.driver.ok_or(Fault::Unresolved)?;

                let Value::Real(x) = view.read(ReadIr::Draw(driver), results)? else {
                    return Err(Fault::Type);
                };

                Ok(x)
            })?;

            if view.plan.trace {
                records.push(Record {
                    at: e.at,
                    sequence: view.data.sequence + 1,
                    route: e.route,
                    delivery: e.id,
                    outcome: Outcome::Published(i as u32, value),
                });
            }

            for j in index.outgoing(i as u32) {
                let link = p.links[j];
                let target = p.roles[link.to as usize];
                let mode = p.definitions[target.definition as usize].input.unwrap().mode;

                let identity = if mode == Multiplicity::Sum {
                    // Without contributor tracing retain one proposal per sink.
                    // Never iterate the map for delivery order.
                    if !view.plan.trace {
                        let amount = i128::from(units(value)?);

                        match self.totals.entry(link.to) {
                            Entry::Occupied(mut entry) => {
                                *entry.get_mut() += amount;
                                continue;
                            }
                            Entry::Vacant(entry) => {
                                entry.insert(amount);
                            }
                        }
                    }

                    0
                } else {
                    *cause.get_or_insert_with(|| {
                        occurrence(
                            4,
                            &[
                                role.key,
                                view.plan.route_ids[e.route as usize].0,
                                e.occurrence,
                                e.revision,
                            ],
                        )
                    })
                };

                self.proposals.push(Proposal {
                    parent,
                    target: target.key,
                    link: link.key,
                    cause: identity,
                    role: link.to,
                    at,
                    value,
                });
            }
        }

        Ok(())
    }

    pub fn enqueue(
        &mut self,
        plan: &millrace_execution_ir::dynamics::DynamicPlan,
        data: &Snapshot,
        due: &[Delivery],
        sends: &mut Vec<Delivery>,
        records: &mut Vec<Record>,
    ) -> Result<(), Fault> {
        let p = plan.network.as_ref().unwrap();

        self.proposals.sort_unstable_by_key(|a| (a.target, a.link, a.cause, a.parent));

        let mut rest = &self.proposals[..];

        while let Some(first) = rest.first() {
            let role = p.roles[first.role as usize];
            let input = p.definitions[role.definition as usize].input.unwrap();
            let mut end = 1;

            let (value, identity, revision) = if input.mode == Multiplicity::Sum {
                while end < rest.len() && rest[end].target == first.target {
                    end += 1;
                }

                // The reduction owns one occurrence per source batch.
                // Regrouping its contributors must not resample consumers.
                let at = due[first.parent].at;
                let key = occurrence(5, &[first.target, at.tick, u64::from(at.batch)]);

                let total = if plan.trace {
                    let mut total = 0i128;

                    for item in &rest[..end] {
                        total += i128::from(units(item.value)?);
                    }

                    total
                } else {
                    self.totals[&first.role]
                };

                (quantity(input.port.kind, total)?, key, 0)
            } else {
                (
                    first.value,
                    occurrence(6, &[first.cause, first.link, first.target]),
                    due[first.parent].revision,
                )
            };

            let id = data
                .next
                .checked_add(sends.len() as u64)
                .filter(|&v| v < u64::MAX)
                .ok_or(Fault::Exhausted)?;

            sends.push(Delivery {
                id,
                occurrence: identity,
                revision,
                route: role.inbox.unwrap(),
                occurred: data.tick,
                at: first.at,
                precedence: None,
                fields: Payload::Scalar(value),
            });

            if plan.trace {
                for item in &rest[..end] {
                    let e = &due[item.parent];

                    records.push(Record {
                        at: e.at,
                        sequence: data.sequence + 1,
                        route: e.route,
                        delivery: e.id,
                        outcome: Outcome::Routed { link: item.link, delivery: id },
                    });
                }
            }

            rest = &rest[end..];
        }

        Ok(())
    }
}
