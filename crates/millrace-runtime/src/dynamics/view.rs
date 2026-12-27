use millrace_accounting::dynamics::Transaction;
use millrace_diagnostics::dynamics::Fault;
use millrace_execution_ir::dynamics::DynamicPlan;
use millrace_expression_ir::dynamics::ReadIr;
use millrace_stochastic::{Address, sample};
use millrace_symbols::dynamics::{Delivery, Value};
use std::collections::HashMap;

use super::Snapshot;

pub(super) struct View<'a> {
    pub plan: &'a DynamicPlan,
    pub data: &'a Snapshot,
    pub event: &'a Delivery,
    pub due: &'a [Delivery],
    pub visible: &'a [usize],
    pub services: Option<&'a millrace_accounting::institutions::Changes>,
    pub post: Option<(&'a Transaction, &'a HashMap<u32, Value>)>,
}

impl View<'_> {
    fn deliveries(&self, route: u32) -> impl DoubleEndedIterator<Item = &Delivery> {
        let route = self
            .plan
            .families
            .as_ref()
            .map_or(route, |f| f.routes.slot(route, self.plan.route(self.event.route).lane));

        let start = self.visible.partition_point(|&i| self.due[i].route < route);
        let end = self.visible.partition_point(|&i| self.due[i].route <= route);
        let now = self.event.at.tick;
        let ttl = self.plan.route(route).validity;

        static EMPTY: std::collections::VecDeque<Delivery> = std::collections::VecDeque::new();

        let history = self.plan.history_slot(route).map_or(&EMPTY, |i| &self.data.history[i]);
        let first = history.partition_point(|e| ttl.is_some_and(|n| now - e.at.tick >= n));

        history
            .range(first..)
            .chain(self.visible[start..end].iter().map(|&i| &self.due[i]))
    }

    pub fn read(&self, x: ReadIr, results: &[Option<Value>]) -> Result<Value, Fault> {
        let e = self.event;

        let x = if let Some(f) = &self.plan.families {
            let lane = self.plan.route(e.route).lane;

            match x {
                ReadIr::State(i) => ReadIr::State(f.states.slot(i, lane)),
                ReadIr::Inventory(i) => ReadIr::Inventory(f.positions.slot(i, lane)),
                ReadIr::Generation(i) => ReadIr::Generation(f.mandates.slot(i, lane)),
                ReadIr::Balance(i) => ReadIr::Balance(f.accounts.slot(i, lane)),
                ReadIr::Available(i) => ReadIr::Available(f.accounts.slot(i, lane)),
                ReadIr::Literal(Value::Account(i)) => ReadIr::Literal(Value::Account(f.accounts.slot(i, lane))),
                x => x,
            }
        } else {
            x
        };

        let r = &self.data.resources;
        let live = |i| self.plan.market.live(i, e.at.tick).then_some(()).ok_or(Fault::Provider);

        if let ReadIr::Balance(i) | ReadIr::Available(i) = x {
            live(i)?
        }

        let value =
            match x {
                ReadIr::Inventory(i) => {
                    let pos = self.plan.market.positions[i as usize];

                    live(pos.account)?;

                    let stock = self.post.map_or(r.positions[i as usize], |(tx, _)| tx.journal.stock(r, i));

                    Value::Shares {
                        asset: self.plan.market.instruments[pos.instrument as usize].asset,
                        units: stock.units,
                    }
                }
                ReadIr::Generation(i) => {
                    let m = self.plan.market.institutions.mandates[i as usize];

                    live(m.account)?;

                    Value::Int(
                        self.services.and_then(|s| s.generation(i)).unwrap_or_else(|| {
                            self.data.market.registers.as_ref().unwrap().members[i as usize].generation
                        }),
                    )
                }
                ReadIr::Principal(i) => {
                    let d = self.plan.market.institutions.desks[i as usize];

                    live(d.lender)?;
                    live(self.plan.market.institutions.mandates[d.borrower as usize].account)?;

                    Value::Money {
                        unit: self.plan.accounts[d.lender as usize].unit,
                        minor: self.services.and_then(|s| s.principal(i)).unwrap_or_else(|| {
                            self.data.market.registers.as_ref().unwrap().lines[i as usize].outstanding
                        }),
                    }
                }
                ReadIr::Volume(i) => {
                    let market = &self.plan.market;
                    let b = &market.institutions.books[i as usize];
                    let v = &market.venues[b.venue as usize];

                    let units = self
                        .services
                        .and_then(|s| s.volume(i))
                        .unwrap_or_else(|| self.data.market.registers.as_ref().unwrap().volume[i as usize]);

                    Value::Shares {
                        asset: market.instruments[v.instrument as usize].asset,
                        units,
                    }
                }
                ReadIr::Sold(i) => {
                    let w = self.plan.market.institutions.shops[i as usize];
                    let p = self.plan.market.positions[w.position as usize];

                    live(p.account)?;

                    Value::Shares {
                        asset: self.plan.market.instruments[p.instrument as usize].asset,
                        units: self.services.and_then(|s| s.sold(i)).unwrap_or_else(|| {
                            self.data.market.registers.as_ref().unwrap().production[i as usize].sold
                        }),
                    }
                }
                ReadIr::Outstanding(i) => {
                    let c = &self.plan.claims[i as usize];

                    live(c.from)?;
                    live(c.to)?;

                    let debt = self.post.map_or(r.debts[i as usize], |(tx, _)| tx.journal.debt(r, i));

                    Value::Money {
                        unit: self.plan.accounts[c.from as usize].unit,
                        minor: debt.balance,
                    }
                }
                ReadIr::Solution { problem, variable } => {
                    let value = self.data.market.solution(problem).ok_or(Fault::Missing)?[variable as usize];

                    crate::market::solution(
                        self.plan.market.problems[problem as usize].variables[variable as usize].unit,
                        value,
                    )?
                }
                ReadIr::Available(i) => {
                    let minor = self.post.map_or_else(
                        || self.data.cash[i as usize] - r.locked[i as usize],
                        |(tx, _)| tx.balance(&self.data.cash, i) - tx.journal.locked(r, i),
                    );

                    Value::Money { unit: self.plan.accounts[i as usize].unit, minor }
                }
                ReadIr::Literal(v) => v,
                ReadIr::Field(i) => e.fields.get(i as usize).ok_or(Fault::Missing)?,
                ReadIr::State(i) => self
                    .post
                    .and_then(|(_, writes)| writes.get(&i).copied())
                    .unwrap_or(self.data.state[i as usize]),
                ReadIr::Balance(i) => Value::Money {
                    unit: self.plan.accounts[i as usize].unit,
                    minor: self
                        .post
                        .map_or_else(|| self.data.cash[i as usize], |(ledger, _)| ledger.balance(&self.data.cash, i)),
                },
                ReadIr::Process(i) => Value::Real(self.data.flows[i as usize].value),
                ReadIr::Draw(i) => {
                    let d = &self.plan.drivers[i as usize];
                    let address = Address { occurrence: e.occurrence, purpose: e.revision };

                    Value::Real(sample(d, self.data.realisation, address).map_err(|_| Fault::Numerical)?)
                }
                ReadIr::Present(i) => Value::Bool(self.deliveries(i).next_back().is_some()),
                ReadIr::Absent(i) => Value::Bool(self.deliveries(i).next_back().is_none()),
                ReadIr::Visible { route, field } | ReadIr::Sample { route, field } => {
                    let mut history = self.deliveries(route).rev();
                    let d = history.next().ok_or(Fault::Missing)?;

                    // A stale tie cannot make a current-instant sample ambiguous.
                    if matches!(x, ReadIr::Sample { .. }) && d.at != e.at {
                        return Err(Fault::Missing);
                    }

                    if history
                        .next()
                        .is_some_and(|other| other.at == d.at && other.precedence == d.precedence)
                    {
                        return Err(Fault::Ordering);
                    }

                    d.fields.get(field as usize).ok_or(Fault::Type)?
                }
                ReadIr::Accumulate { route, field, ticks, include_start, include_end } => {
                    let now = e.at.tick;
                    let mut total: Option<Value> = None;

                    for d in self.deliveries(route).rev() {
                        let age = now - d.at.tick;

                        if age > ticks || age == ticks && !include_start {
                            break;
                        }

                        if age == 0 && !include_end {
                            continue;
                        }

                        let v = d.fields.get(field as usize).ok_or(Fault::Type)?;

                        total = Some(match total {
                            None => v,
                            Some(a) => a.checked_add(v).ok_or(Fault::Numerical)?,
                        });
                    }

                    total.ok_or(Fault::Missing)?
                }
                ReadIr::Result(i) => results.get(i as usize).copied().flatten().ok_or(Fault::Kernel)?,
            };

        if let Value::Account(i) = value {
            live(i)?
        }

        Ok(value)
    }

    pub fn input(&self, i: usize) -> Result<Value, Fault> {
        let route = self.plan.route(self.event.route);
        let call = route.call.as_ref().ok_or(Fault::Kernel)?;

        if let Some(f) = &self.plan.families
            && let Some(&column) = f.parameters.get(&(call.kernel, i))
        {
            return Ok(f.columns[column][route.lane as usize]);
        }

        let x = call.inputs.get(i).ok_or(Fault::Kernel)?.1.ok_or(Fault::Missing)?;

        self.read(x, &[])
    }
}

impl View<'_> {
    pub fn draw(
        &self,
        site: u64,
        shared: bool,
        primitive: millrace_symbols::clocks::Primitive,
    ) -> Result<Value, Fault> {
        let route = self.plan.route(self.event.route);

        let scope = if shared {
            0
        } else {
            self.plan.actor_ids[route.recipient as usize].0
        };

        let stream = millrace_stochastic::Stream::occurrence(self.data.realisation, scope, site, shared);
        let occurrence = self.event.occurrence;

        stream.primitive(occurrence, primitive).map_err(|_| Fault::Numerical)
    }
}
