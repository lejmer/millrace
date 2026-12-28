use super::{Outcome, Queue, Record, Snapshot, view::View};
use millrace_accounting::dynamics::{Request, Transaction};
use millrace_backend::dynamics::{Kernels, Ports};
use millrace_diagnostics::dynamics::Fault;
use millrace_execution_ir::dynamics::DynamicPlan;
use millrace_expression_ir::dynamics::{EffectIr, Posting, ReadIr};
use millrace_symbols::dynamics::{CancellationRule, Delivery, Payload, Time, Value};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Batch {
    dispatch: super::network::Dispatch,
    pub(super) ledger: Transaction,
    pub(super) market: millrace_markets::Trial,
    pub(super) writes: super::writes::Writes,
    changes: HashMap<u32, (f64, bool)>,
    cancelled: HashSet<u64>,
    visible: Vec<usize>,
    sends: Vec<Delivery>,
    records: Vec<Record>,
    results: Vec<Option<Value>>,
    captured: Vec<Option<Value>>,
    pub current: Option<u64>,
}

fn message(
    data: &Snapshot,
    sends: &mut Vec<Delivery>,
    parent: &Delivery,
    site: (&DynamicPlan, u32),
    route: u32,
    at: Time,
    fields: Payload,
) -> Result<u64, Fault> {
    let id = data
        .next
        .checked_add(sends.len() as u64)
        .filter(|i| *i < u64::MAX)
        .ok_or(Fault::Exhausted)?;

    let (plan, index) = site;

    let origin = &plan.route(parent.route);

    // Queue sequence numbers must not couple interventions. Follow causal ancestry.
    let occurrence = super::occurrence(
        1,
        &[
            parent.occurrence,
            parent.revision,
            plan.route_ids[parent.route as usize].0,
            origin.actions[index as usize].key,
            plan.route_ids[route as usize].0,
        ],
    );

    sends.push(Delivery {
        id,
        occurrence,
        revision: parent.revision,
        route,
        occurred: data.tick,
        at,
        precedence: None,
        fields,
    });

    Ok(id)
}

fn record(data: &Snapshot, e: &Delivery, outcome: Outcome) -> Record {
    Record {
        at: e.at,
        sequence: data.sequence + 1,
        route: e.route,
        delivery: e.id,
        outcome,
    }
}

impl Batch {
    fn freeze(&mut self, plan: &DynamicPlan, data: &Snapshot, queue: &Queue, due: &[Delivery]) -> Result<(), Fault> {
        self.cancelled.clear();
        self.visible.clear();

        for e in due {
            self.current = Some(e.id);

            let r = &plan.route(e.route);

            for action in &r.actions {
                let EffectIr::Cancel(id) = action.effect else {
                    continue;
                };

                if action.when.is_some() {
                    return Err(Fault::Cancellation);
                }

                let target = if let Some(pending) = queue.get(id) {
                    pending
                } else {
                    let i = due.binary_search_by_key(&id, |x| x.id).map_err(|_| Fault::Missing)?;
                    let event = &due[i];

                    if plan
                        .route(event.route)
                        .actions
                        .iter()
                        .any(|a| matches!(a.effect, EffectIr::Cancel(_)))
                    {
                        return Err(Fault::Cancellation);
                    }

                    if plan.route(event.route).source != r.recipient {
                        return Err(Fault::Access);
                    }

                    match plan.cancellation {
                        CancellationRule::ExecuteFirst => continue,
                        CancellationRule::RejectTie => return Err(Fault::Conflict),
                        CancellationRule::CancelFirst => event,
                    }
                };

                if plan.route(target.route).source != r.recipient {
                    return Err(Fault::Access);
                }

                if !self.cancelled.insert(id) {
                    return Err(Fault::Duplicate);
                }

                self.records.push(record(data, e, Outcome::Cancelled(id)));
            }
        }

        self.visible
            .extend((0..due.len()).filter(|&i| !self.cancelled.contains(&due[i].id)));

        self.visible
            .sort_unstable_by_key(|&i| (due[i].route, due[i].precedence, due[i].id));

        Ok(())
    }

    pub fn prepare(
        &mut self,
        plan: &DynamicPlan,
        data: &Snapshot,
        queue: &Queue,
        due: &[Delivery],
        kernels: &mut impl Kernels,
    ) -> Result<(), Fault> {
        self.ledger.clear();
        self.market.reset(&data.market);
        self.writes.clear();
        self.changes.clear();
        self.sends.clear();
        self.dispatch.clear();
        self.records.clear();
        self.captured.clear();
        self.current = None;

        data.sequence.checked_add(1).ok_or(Fault::Exhausted)?;
        self.freeze(plan, data, queue, due)?;

        for (parent, e) in due.iter().enumerate() {
            if self.cancelled.contains(&e.id) {
                continue;
            }

            self.current = Some(e.id);

            let r = &plan.route(e.route);

            let view = View {
                plan,
                data,
                event: e,
                due,
                visible: &self.visible,
                services: None,
                post: None,
            };

            self.records.push(record(data, e, Outcome::Delivery));
            self.results.clear();

            if let Some(call) = &r.call {
                kernels.evaluate(
                    call.kernel,
                    Ports {
                        count: call.inputs.len(),
                        read: &|i| view.input(i),
                        draw: &|site, shared, p| view.draw(site, shared, p),
                    },
                    &mut self.results,
                )?;

                if call.outputs.len() != self.results.len()
                    || self.results.iter().zip(&call.outputs).any(|(&v, &k)| {
                        let Some(v) = v else {
                            return false;
                        };

                        v.kind(&plan.accounts) != Some(k)
                            || matches!(v, Value::Account(i) if !plan.market.live(i, e.at.tick))
                    })
                {
                    return Err(Fault::Kernel);
                }

                self.captured
                    .extend(self.results[self.results.len() - call.captured..].iter().copied());
            }

            let read = |x| view.read(x, &self.results);

            for (site, action) in r.actions.iter().enumerate() {
                if let Some(guard) = action.when
                    && read(guard)? == Value::Bool(false)
                {
                    continue;
                }

                let outcome = match &action.effect {
                    EffectIr::Market(op) => {
                        let mut op = crate::market::resolve(*op, read)?;

                        // The sender owns the tickets even when every member
                        // sends to a single venue handler (recipient lane zero).
                        if let Some(f) = &plan.families
                            && let millrace_expression_ir::market::MarketOpIr::Invoke { endpoint, .. } = &mut op
                        {
                            use millrace_symbols::institutions::Endpoint;

                            let lane = r.source - f.actors.range(r.body.source).start;

                            match endpoint {
                                Endpoint::Ioc(i) | Endpoint::ReplacePair(i) => *i = f.mandates.slot(*i, lane),
                                service if service.singleton_service() => {}
                                _ => return Err(Fault::Incompatible),
                            }
                        }

                        self.market
                            .commands
                            .push(millrace_markets::Command { delivery: e.id, site: site as u32, op });

                        continue;
                    }
                    EffectIr::Cancel(_) => continue,
                    EffectIr::Next { slot, value } => {
                        let v = read(*value)?;

                        let slot = plan.families.as_ref().map_or(*slot, |f| f.states.slot(*slot, r.lane));

                        self.writes.insert(slot, v)?;

                        Outcome::Write(slot, v)
                    }
                    EffectIr::Check(x) | EffectIr::Record(x) => Outcome::Record(read(*x)?),
                    EffectIr::Require(x) => {
                        if read(*x)? != Value::Bool(true) {
                            return Err(Fault::Invariant);
                        }

                        continue;
                    }
                    EffectIr::Send { route, delay, fields } => {
                        let at = e.at.after(*delay).ok_or(Fault::InvalidTime)?;
                        let values = fields.iter().map(|&x| read(x)).collect::<Result<Payload, _>>()?;

                        if values
                            .iter()
                            .any(|v| matches!(v, Value::Account(i) if !plan.market.live(i, at.tick)))
                        {
                            return Err(Fault::Provider);
                        }

                        let mut targets = plan.targets(*route, r.lane);
                        let last = targets.next_back().ok_or(Fault::Missing)?;

                        for target in targets {
                            let id =
                                message(data, &mut self.sends, e, (plan, site as u32), target, at, values.clone())?;

                            self.records.push(record(data, e, Outcome::Queued(id)));
                        }

                        Outcome::Queued(message(data, &mut self.sends, e, (plan, site as u32), last, at, values)?)
                    }
                    EffectIr::Transfer { from, to, amount, posting, priority, notice } => {
                        // Only the two literal slots named by an opening obligation
                        // are contract references. General account reads stay protected.
                        let endpoint = |x| match (*posting, x) {
                            (Posting::Settle(i), ReadIr::Literal(Value::Account(a))) => {
                                let claim = &plan.claims[i as usize];

                                if a != claim.from && a != claim.to {
                                    return Err(Fault::Access);
                                }

                                Ok(Value::Account(a))
                            }
                            _ => read(x),
                        };

                        let (Value::Account(from), Value::Account(to), Value::Money { unit, minor }) =
                            (endpoint(*from)?, endpoint(*to)?, read(*amount)?)
                        else {
                            return Err(Fault::Type);
                        };

                        self.ledger.requests.push(Request {
                            site: site as u32,
                            owner: r.recipient,
                            delivery: e.id,
                            from,
                            to,
                            unit,
                            amount: minor,
                            posting: *posting,
                            priority: *priority,
                            notice: *notice,
                            accepted: false,
                        });

                        continue;
                    }
                    EffectIr::Rate { process, value }
                    | EffectIr::Intensity { process, value }
                    | EffectIr::Observe { process, value, .. }
                    | EffectIr::Jump { process, value } => {
                        let Value::Real(v) = read(*value)? else {
                            return Err(Fault::Type);
                        };

                        let old = &data.flows[*process as usize];
                        let intensity = matches!(action.effect, EffectIr::Intensity { .. });
                        let rate = intensity || matches!(action.effect, EffectIr::Rate { .. });

                        let observed = matches!(action.effect, EffectIr::Observe { .. });
                        let start = plan.evolution_start(*process as usize);

                        if observed && e.at.tick > start {
                            return Err(Fault::Late);
                        }

                        if !observed && e.at.tick < start {
                            return Err(Fault::Conflict);
                        }

                        let next = if rate || observed {
                            v
                        } else {
                            old.value + v
                        };

                        if rate && next < 0. && plan.integration.clock_sources.get(*process as usize) == Some(&true) {
                            return Err(Fault::InvalidTime);
                        }

                        if !next.is_finite() || intensity && next < 0.0 {
                            return Err(Fault::Numerical);
                        }

                        if self.changes.insert(*process, (next, rate)).is_some() {
                            return Err(Fault::Conflict);
                        }

                        if intensity {
                            Outcome::Intensity(*process, v)
                        } else if rate {
                            Outcome::Rate(*process, v)
                        } else {
                            if let Some(g) = plan.processes[*process as usize].guard
                                && old.armed
                                && g.active(next)
                            {
                                let at = e.at.after(0).ok_or(Fault::InvalidTime)?;

                                let id = message(
                                    data,
                                    &mut self.sends,
                                    e,
                                    (plan, site as u32),
                                    g.route,
                                    at,
                                    Payload::new(),
                                )?;

                                self.records.push(record(data, e, Outcome::Queued(id)));
                            }

                            if observed {
                                Outcome::Observed(*process, v)
                            } else {
                                Outcome::Jump(*process, v)
                            }
                        }
                    }
                };

                self.records.push(record(data, e, outcome));
            }

            if let Some(network) = &plan.network {
                self.dispatch
                    .publish(network, &view, &self.results, parent, &mut self.records)?;
            }
        }

        if plan.network.is_some() {
            self.dispatch.enqueue(plan, data, due, &mut self.sends, &mut self.records)?;
        }

        if !self.market.commands.is_empty() {
            let mut ledger = millrace_accounting::market::Ledger {
                plan,
                resources: &data.resources,
                cash: &data.cash,
                tx: &mut self.ledger,
                tick: data.tick,
            };

            self.market
                .resolve(&mut ledger, &data.market, due[0].at, due, |key, rank, group| {
                    millrace_stochastic::Stream::venue_order(data.realisation, key, due[0].at, rank, group)
                })
                .inspect_err(|_| self.current = self.market.current)?;

            let parent = |id| &due[due.binary_search_by_key(&id, |x| x.id).unwrap()];

            for (i, event) in self.market.events.iter().enumerate() {
                self.records.push(record(
                    data,
                    parent(event.delivery),
                    Outcome::Market(data.market.events.len() + i),
                ));
            }

            for n in self.market.notices.drain(..) {
                self.current = Some(n.delivery);

                let e = parent(n.delivery);
                let id = message(data, &mut self.sends, e, (plan, n.site), n.route, n.at, n.fields)?;

                // Trade identity must survive unrelated simultaneous sends.
                let pending = self.sends.last_mut().unwrap();

                pending.precedence = n.precedence;

                pending.occurrence = super::occurrence(
                    3,
                    &[
                        pending.occurrence,
                        n.cause[0],
                        n.cause[1],
                        n.cause[2],
                        n.cause[3],
                    ],
                );

                self.records.push(record(data, e, Outcome::Queued(id)));
            }
        }

        self.ledger
            .resolve(plan, &data.cash, &data.posted, &data.resources, data.tick)
            .inspect_err(|_| self.current = self.ledger.current)?;

        for request in &self.ledger.requests {
            let e = &due[due.binary_search_by_key(&request.delivery, |event| event.id).unwrap()];

            self.current = Some(e.id);

            let Request { from, to, amount, accepted, .. } = *request;

            self.records
                .push(record(data, e, Outcome::Payment { from, to, amount, accepted }));

            if let Some((route, delay)) = request.notice {
                let at = e.at.after(delay).ok_or(Fault::InvalidTime)?;

                let fields = Payload::from_slice(&[
                    Value::Bool(accepted),
                    Value::Money { unit: request.unit, minor: amount },
                ]);

                let id = message(data, &mut self.sends, e, (plan, request.site), route, at, fields)?;

                self.records.push(record(data, e, Outcome::Queued(id)));
            }
        }

        let mut captured = self.captured.as_slice();

        for e in due {
            if self.cancelled.contains(&e.id) {
                continue;
            }

            if let Some(call) = &plan.route(e.route).call {
                self.current = Some(e.id);

                let view = View {
                    plan,
                    data,
                    event: e,
                    due,
                    visible: &self.visible,
                    services: self.market.changes(),
                    post: Some((&self.ledger, &self.writes)),
                };

                let (guards, rest) = captured.split_at(call.captured);

                captured = rest;

                let count = call.inputs.len();

                let read = |i: usize| {
                    if i < count {
                        view.input(i)
                    } else {
                        guards.get(i - count).copied().flatten().ok_or(Fault::Kernel)
                    }
                };

                kernels.validate_post(
                    call.kernel,
                    Ports {
                        count: count + guards.len(),
                        read: &read,
                        draw: &|_, _, _| Err(Fault::Kernel),
                    },
                )?;
            }
        }

        Ok(())
    }

    pub(super) fn history_cost(&self, plan: &DynamicPlan) -> usize {
        let archived = self.visible.len();

        let records = if plan.trace {
            self.records.len()
        } else {
            0
        };

        archived
            .saturating_add(self.sends.len())
            .saturating_mul(size_of::<Delivery>())
            .saturating_add(records.saturating_mul(size_of::<Record>()))
    }

    // Called only after settlement, postconditions and admission succeeded.
    pub(super) fn capture(&self, data: &Snapshot, due: &[Delivery], out: &mut super::Commit) {
        out.records.extend_from_slice(&self.records);

        if out.envelopes {
            out.deliveries.extend(self.visible.iter().map(|&i| due[i].clone()));
        }

        out.event_base = data.market.events.len();
        out.events.extend_from_slice(&self.market.events);
        out.solution_base = data.market.solutions.len();
        out.solutions.extend_from_slice(self.market.solution_values());
    }

    pub fn commit(&mut self, plan: &DynamicPlan, data: &mut Snapshot, queue: &mut Queue, due: &mut Vec<Delivery>) {
        data.last = Some(due[0].at);
        data.sequence += 1;
        data.same_time += 1;
        self.ledger.commit(&mut data.cash, &mut data.posted, &mut data.resources);
        self.market.commit(&mut data.market, due[0].at, plan.trace);

        for (slot, v) in self.writes.iter() {
            data.state[slot as usize] = v
        }

        for (&i, &(x, rate)) in &self.changes {
            let flow = &mut data.flows[i as usize];

            flow.reset(data.tick, x, rate);
        }

        for &id in &self.cancelled {
            queue.cancel(id)
        }

        data.next += self.sends.len() as u64;

        for e in self.sends.drain(..) {
            queue.insert(e)
        }

        for &i in &self.visible {
            let e = &mut due[i];

            if let Some(slot) = plan.history_slot(e.route) {
                data.expirations.commit(
                    &mut data.history[slot],
                    plan.history_needs[plan.route(e.route).template as usize],
                    e,
                );
            }
        }

        data.expirations.advance(plan, &mut data.history, data.tick);
        due.clear();

        if !plan.trace {
            return;
        }

        for r in self.records.drain(..) {
            data.trace.push(r)
        }
    }
}
