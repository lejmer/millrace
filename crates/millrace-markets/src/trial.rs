use crate::{Decision, Event, Refusal, State, Status, Trade, book::Changes, clearing::Net};
use millrace_accounting::institutions::Changes as ServiceChanges;
use millrace_accounting::market::Ledger;
use millrace_diagnostics::dynamics::Fault;
use millrace_execution_ir::market::MarketPlan;
use millrace_expression_ir::market::MarketOpIr as Op;
use millrace_numerics::market::{Search, SolveError};
use millrace_symbols::{
    dynamics::{CancellationRule, Delivery, Payload, Time},
    institutions::Endpoint,
    market::{ResourceChange, Side, Venue},
};

use std::collections::{HashMap, HashSet};

mod institutions;

const SERVICE_REQUEST: u8 = 11;
const BOOK_REQUEST: u8 = 12;

#[derive(Debug, Clone, Copy)]
pub struct Command {
    pub delivery: u64,
    pub site: u32,
    pub op: Op<i64>,
}

pub struct Notice {
    pub delivery: u64,
    pub site: u32,
    pub cause: [u64; 4],
    pub precedence: Option<u32>,
    pub route: u32,
    pub at: Time,
    pub fields: Payload,
}

fn open(v: &Venue, t: u64) -> bool {
    let i = v.sessions.partition_point(|&(_, end)| end <= t);

    v.sessions.get(i).is_some_and(|&(start, _)| start <= t)
}

/// Phase is a rule of the mechanism. Identity only orders independent work.
/// Competing instructions without an explicit priority fail validation.
fn key(p: &MarketPlan, c: Command) -> (u8, u32, u32) {
    match c.op {
        Op::Invoke { endpoint, rank } => match endpoint {
            Endpoint::Enter(i) | Endpoint::Exit(i) | Endpoint::Replace(i) => (10, i, 0),
            Endpoint::ReplacePair(i) | Endpoint::Ioc(i) => {
                let [ticket, _] = p.institutions.mandates[i as usize].tickets.unwrap();

                (BOOK_REQUEST, p.tickets[ticket as usize].venue, rank)
            }
            _ => (SERVICE_REQUEST, rank, endpoint.index()),
        },
        Op::Clear { venue } => (0, venue, 0),
        Op::Service { claim, .. } => (1, claim, 0),
        Op::Convert { from, .. } => (2, from, 0),
        Op::Supply { position, .. } => (3, position, 0),
        Op::Move { from, .. } => (4, from, 0),
        Op::Mark { instrument, .. } => (5, instrument, 0),
        Op::Withdraw { ticket } => {
            let venue = p.tickets[ticket as usize].venue;
            let early = matches!(p.venues[venue as usize].tie, CancellationRule::CancelFirst);

            (
                if early {
                    6
                } else {
                    9
                },
                venue,
                ticket,
            )
        }
        Op::Place { ticket, rank, .. } | Op::Amend { ticket, rank, .. } => (7, p.tickets[ticket as usize].venue, rank),
        Op::Solve { problem } => (8, problem, 0),
    }
}

#[derive(Default)]
pub struct Trial {
    pub commands: Vec<Command>,
    pub notices: Vec<Notice>,
    pub events: Vec<Event>,
    pub current: Option<u64>,
    pub(super) fills: Vec<Trade>,
    pub(super) cleared: HashMap<usize, usize>,
    pub(super) participants: Vec<u32>,
    books: HashMap<(bool, u32), u32>,
    pub(super) net: HashMap<u32, Net>,
    pub(super) scheduled: HashSet<u32>,
    pub(super) debits: HashSet<u32>,
    withdrawing: HashSet<u32>,
    revisions: HashSet<u32>,
    services: Option<Box<ServiceChanges>>,
    book: Changes,
    search: Search,
    solutions: Vec<i64>,
}

impl Trial {
    pub fn changes(&self) -> Option<&ServiceChanges> {
        self.services.as_deref()
    }

    pub fn solution_values(&self) -> &[i64] {
        &self.solutions
    }

    pub fn reset(&mut self, old: &State) {
        if let Some(changes) = &mut self.services {
            changes.reset();
        }

        self.books.clear();
        self.solutions.clear();
        self.commands.clear();
        self.notices.clear();
        self.events.clear();
        self.fills.clear();
        self.cleared.clear();
        self.scheduled.clear();
        self.debits.clear();
        self.withdrawing.clear();
        self.revisions.clear();
        self.current = None;
        self.book.reset(&old.book);
    }

    /// Settlement order within a venue is fill order. A deferred clearing
    /// leaves its whole prefix live and emits no archive rows.
    pub fn settlements<'a>(&'a self, old: &'a State, at: Time) -> impl Iterator<Item = (usize, Trade)> + 'a {
        self.events.iter().filter_map(move |e| {
            let Decision::Settled(id) = e.decision else {
                return None;
            };

            let mut trade = if id >= old.trade_count() {
                self.fills[id - old.trade_count()]
            } else {
                *old.resident(id).expect("validated settlement")
            };

            trade.settled = Some(at);

            Some((id, trade))
        })
    }

    pub fn commit(&mut self, s: &mut State, at: Time, trace: bool) {
        if let Some(changes) = &mut self.services {
            changes.commit(s.registers.as_mut().unwrap());
        }

        self.book.commit(&mut s.book);

        if trace {
            s.solutions.append(&mut self.solutions);
        }

        for (&venue, &end) in &self.cleared {
            s.settle(venue, end, at);
        }

        let first = s.trade_count();

        if !self.fills.is_empty()
            && let Some(r) = &mut s.registers
            && r.tape_origin.is_none_or(|(t, _)| t != at.tick)
        {
            r.tape_origin = Some((at.tick, first));
        }

        for trade in self.fills.drain(..) {
            s.fill(trade);
        }

        let base = s.solutions.len();

        for mut event in self.events.drain(..) {
            if let Decision::Solution { problem, ref mut values, .. } = event.decision {
                let latest = &mut s.latest[problem as usize];

                if !trace {
                    // Each problem has fixed arity. Retain its current vector only.
                    let range = values.start - base..values.end - base;

                    if let Some(i) = *latest {
                        let Decision::Solution { values: old, .. } = &s.events[i].decision else {
                            unreachable!()
                        };

                        s.solutions[old.clone()].copy_from_slice(&self.solutions[range]);
                        *values = old.clone();
                        s.events[i] = event;
                        continue;
                    }

                    let start = s.solutions.len();

                    s.solutions.extend_from_slice(&self.solutions[range]);
                    *values = start..s.solutions.len();
                }

                *latest = Some(s.events.len())
            } else if !trace {
                continue;
            }

            s.events.push(event);
        }
    }

    pub(super) fn record(&mut self, at: Time, c: Command, decision: Decision) {
        self.events.push(Event { at, delivery: c.delivery, site: c.site, decision })
    }

    pub fn resolve(
        &mut self,
        l: &mut Ledger<'_>,
        old: &State,
        at: Time,
        due: &[Delivery],
        mut lottery: impl FnMut(u64, u32, &mut [Command]),
    ) -> Result<(), Fault> {
        let p = &l.plan.market;

        self.commands.sort_unstable_by_key(|c| (key(p, *c), c.delivery, c.site));

        let delivery = |id| &due[due.binary_search_by_key(&id, |x| x.id).unwrap()];

        if !p.books.is_empty() {
            for group in self.commands.chunk_by_mut(|a, b| key(p, *a) == key(p, *b)) {
                let (phase, venue, rank) = key(p, group[0]);

                if phase != BOOK_REQUEST || group.len() == 1 {
                    continue;
                }

                let identity = |c: &Command| {
                    let d = delivery(c.delivery);

                    (l.plan.route_ids[d.route as usize].0, d.occurrence, d.revision)
                };

                group.sort_unstable_by_key(identity);

                if group.windows(2).any(|w| identity(&w[0]) == identity(&w[1])) {
                    return Err(Fault::Duplicate);
                }

                lottery(p.book(venue).unwrap().lottery, rank, group);
            }
        }

        for c in &self.commands {
            self.current = Some(c.delivery);

            if let Op::Withdraw { ticket } = c.op
                && !self.withdrawing.insert(ticket)
            {
                return Err(Fault::Conflict);
            }

            if let Op::Place { ticket, .. } | Op::Amend { ticket, .. } = c.op {
                let t = p.tickets[ticket as usize];

                l.authorize(p.positions[t.position as usize].account)?;

                let resource = match t.side {
                    Side::Buy if p.venues[t.venue as usize].collateral_per_lot == 0 => continue,
                    Side::Buy => (true, p.positions[t.position as usize].account),
                    Side::Sell => (false, t.position),
                };

                if self.books.insert(resource, t.venue).is_some_and(|venue| venue != t.venue) {
                    return Err(Fault::Conflict);
                }
            }
        }

        let mut last = None;

        for i in 0..self.commands.len() {
            let c = self.commands[i];

            self.current = Some(c.delivery);

            let priority = key(p, c);

            if last.replace(priority) == Some(priority) && !matches!(priority.0, BOOK_REQUEST | SERVICE_REQUEST) {
                if matches!(c.op, Op::Clear { .. }) {
                    continue;
                }

                return Err(Fault::Conflict);
            }

            if let Op::Service { amount: Some(_), claim, .. } = c.op
                && !self.debits.insert(l.plan.claims[claim as usize].to)
            {
                return Err(Fault::Conflict);
            }

            if let Op::Convert { from, quote, .. } = c.op
                && (!self.debits.insert(from) || !self.debits.insert(p.quotes[quote as usize].terms_account))
            {
                return Err(Fault::Conflict);
            }

            let decision = match c.op {
                Op::Invoke { endpoint, rank } => {
                    self.invoke(l, old, delivery(c.delivery), c, endpoint, rank)?;
                    continue;
                }
                Op::Clear { venue } => {
                    self.clear_due(l, old, at, c, venue)?;
                    continue;
                }
                Op::Supply { position, change, quantity } => {
                    let pos = p.positions[position as usize];

                    l.authorize(pos.account)?;

                    let inst = p.instruments[pos.instrument as usize];

                    if quantity <= 0 || quantity % inst.increment != 0 {
                        return Err(Fault::Instrument);
                    }

                    let delta = if change == ResourceChange::Issue {
                        quantity
                    } else {
                        -quantity
                    };

                    let accepted = delta > 0 || l.tx.journal.uncommitted(l.resources, position) >= quantity;

                    if accepted {
                        l.tx.journal.supply(l.resources, position, pos.instrument, delta)?
                    }

                    Decision::Supply { position, delta, accepted }
                }
                Op::Move { from, to, quantity } => {
                    let pos = p.positions[from as usize];

                    l.authorize(pos.account)?;
                    l.authorize(p.positions[to as usize].account)?;

                    if quantity <= 0 || quantity % p.instruments[pos.instrument as usize].increment != 0 {
                        return Err(Fault::Instrument);
                    }

                    let accepted = l.tx.journal.uncommitted(l.resources, from) >= quantity;

                    if accepted {
                        l.tx.journal.transfer(l.resources, from, to, quantity)?
                    }

                    Decision::Move { from, to, quantity, accepted }
                }
                Op::Mark { instrument, price } => {
                    l.tx.journal.mark(instrument, price)?;

                    Decision::Mark { instrument, price }
                }
                Op::Service { claim, operation, amount } => {
                    let accepted = l.service(claim, operation, amount)?;

                    Decision::Contract {
                        claim,
                        operation,
                        accepted,
                        balance: l.tx.journal.debt(l.resources, claim).balance,
                    }
                }
                Op::Convert { quote, from, to, amount } => {
                    let received = l.convert(p.quotes[quote as usize], from, to, amount)?;

                    Decision::Conversion { quote, amount, received }
                }
                Op::Place { ticket, quantity, limit, .. } | Op::Amend { ticket, quantity, limit, .. } => {
                    let amend = matches!(c.op, Op::Amend { .. });
                    let v = &p.venues[priority.1 as usize];

                    if !self.revisions.insert(ticket)
                        || self.withdrawing.contains(&ticket) && matches!(v.tie, CancellationRule::RejectTie)
                    {
                        return Err(Fault::Conflict);
                    }

                    let o = self.book.get(&old.book, ticket);

                    let refusal = if !open(v, at.tick) {
                        Some(Refusal::Session)
                    } else if limit <= 0 || limit % v.tick != 0 {
                        Some(Refusal::Tick)
                    } else if quantity <= 0 || quantity % v.lot != 0 {
                        Some(Refusal::Lot)
                    } else if amend != (o.status == Status::Open) {
                        Some(Refusal::Status)
                    } else {
                        self.resize(l, old, ticket, quantity, limit)?
                    };

                    self.record(at, c, Decision::Order { ticket, quantity, limit, amend, refusal });

                    if refusal.is_none() && v.auction.is_none() {
                        self.cross(l, old, at, c, priority.1, None)?
                    }

                    continue;
                }
                Op::Withdraw { ticket } => {
                    let o = self.book.get(&old.book, ticket);
                    let accepted = o.status == Status::Open;

                    if accepted {
                        self.resize(l, old, ticket, 0, o.price)?;
                    }

                    Decision::Withdrawal { ticket, accepted }
                }
                Op::Solve { problem } => {
                    let values = self.search.solve(&p.problems[problem as usize]).map_err(|e| match e {
                        SolveError::Infeasible => Fault::NoSolution,
                        SolveError::Ambiguous => Fault::MultipleSolutions,
                        SolveError::Budget => Fault::SolverBudget,
                        SolveError::Overflow => Fault::Numerical,
                    })?;

                    let auction = p.auctions[problem as usize].map(|v| (v, values[0], values[1]));
                    let start = old.solutions.len() + self.solutions.len();
                    let range = start..start + values.len();

                    self.solutions.extend_from_slice(values);

                    self.record(
                        at,
                        c,
                        Decision::Solution {
                            problem,
                            values: range,
                            visited: self.search.visited,
                            fallback: self.search.used_fallback,
                        },
                    );

                    if let Some((venue, price, quantity)) = auction {
                        let v = &p.venues[venue as usize];

                        if !open(v, at.tick)
                            || price <= 0
                            || price % v.tick != 0
                            || quantity < 0
                            || quantity % v.lot != 0
                        {
                            return Err(Fault::NoSolution);
                        }

                        self.cross(l, old, at, c, venue, Some((price, quantity)))?;
                    }

                    continue;
                }
            };

            self.record(at, c, decision);
        }

        Ok(())
    }

    fn resize(
        &mut self,
        l: &mut Ledger<'_>,
        old: &State,
        ticket: u32,
        quantity: i64,
        limit: i64,
    ) -> Result<Option<Refusal>, Fault> {
        let p = &l.plan.market;
        let t = p.tickets[ticket as usize];
        let a = p.positions[t.position as usize].account;

        if quantity > 0 {
            l.authorize(a)?;
        }

        let v = &p.venues[t.venue as usize];
        let delta = quantity - self.book.get(&old.book, ticket).remaining;

        match t.side {
            Side::Sell => {
                if delta > l.tx.journal.uncommitted(l.resources, t.position) {
                    return Ok(Some(Refusal::Inventory));
                }

                l.tx.journal.offer(l.resources, t.position, delta)?;
            }
            Side::Buy => {
                let amount = if p.book(t.venue).is_some() {
                    let previous = self.book.get(&old.book, ticket);

                    quantity.checked_mul(limit).ok_or(Fault::Balance)?
                        - previous.remaining.checked_mul(previous.price).ok_or(Fault::Balance)?
                } else {
                    (delta / v.lot).checked_mul(v.collateral_per_lot).ok_or(Fault::Balance)?
                };

                if amount > l.free(a) {
                    return Ok(Some(Refusal::Collateral));
                }

                l.tx.journal.hold(l.resources, a, amount)?;
            }
        }

        self.book
            .replace(
                p,
                &old.book,
                ticket,
                limit,
                quantity,
                if quantity == 0 {
                    Status::Cancelled
                } else {
                    Status::Open
                },
            )
            .ok_or(Fault::Exhausted)?;

        Ok(None)
    }

    fn cross(
        &mut self,
        l: &mut Ledger<'_>,
        old: &State,
        at: Time,
        c: Command,
        venue: u32,
        auction: Option<(i64, i64)>,
    ) -> Result<(), Fault> {
        let p = &l.plan.market;
        let v = &p.venues[venue as usize];
        let k = 2 * venue as usize;
        let mut left = auction.map_or(i64::MAX, |(_, n)| n);

        while left > 0 {
            let (Some(buy), Some(sell)) = (self.book.head(p, &old.book, k), self.book.head(p, &old.book, k + 1)) else {
                break;
            };

            let b = self.book.get(&old.book, buy);
            let s = self.book.get(&old.book, sell);

            let price = auction.map_or(
                if b.priority < s.priority {
                    b.price
                } else {
                    s.price
                },
                |(x, _)| x,
            );

            if price > b.price || price < s.price {
                break;
            }

            if matches!(v.tie, CancellationRule::RejectTie)
                && (self.withdrawing.contains(&buy) || self.withdrawing.contains(&sell))
            {
                return Err(Fault::Conflict);
            }

            let buyer = p.tickets[buy as usize].position;
            let seller = p.tickets[sell as usize].position;
            let a = p.positions[buyer as usize].account;
            let z = p.positions[seller as usize].account;

            l.authorize(a)?;
            l.authorize(z)?;
            l.authorize(v.fee_account)?;

            if l.plan.accounts[a as usize].owner == l.plan.accounts[z as usize].owner {
                if auction.is_some() {
                    return Err(Fault::NoSolution);
                }

                let ticket = if b.priority > s.priority {
                    buy
                } else {
                    sell
                };

                self.resize(l, old, ticket, 0, self.book.get(&old.book, ticket).price)?;
                self.record(at, c, Decision::SelfTradePrevented { ticket });
                break;
            }

            let quantity = b.remaining.min(s.remaining).min(left);

            left -= quantity;

            let amount = quantity
                .checked_mul(price)
                .and_then(|n| n.checked_mul(p.instruments[v.instrument as usize].multiplier))
                .ok_or(Fault::Balance)?;

            let fee = (quantity / v.lot).checked_mul(v.fee_per_lot).ok_or(Fault::Balance)?;

            amount.checked_add(fee).ok_or(Fault::Balance)?;

            let managed = p.book(venue);
            let instant = managed.is_some() && v.settlement_delay == 0;

            let (collateral, due) = if managed.is_some() {
                // Release price improvement. The executed value stays
                // reserved until delivery versus payment.
                let held = quantity.checked_mul(b.price).ok_or(Fault::Balance)?;

                l.tx.journal.hold(
                    l.resources,
                    a,
                    if instant {
                        -held
                    } else {
                        amount - held
                    },
                )?;

                if instant {
                    l.tx.post(a, -i128::from(amount), amount)?;
                    l.tx.post(z, i128::from(amount), 0)?;

                    (amount, at)
                } else {
                    (amount, at.after(v.settlement_delay).ok_or(Fault::InvalidTime)?)
                }
            } else {
                (
                    (quantity / v.lot).checked_mul(v.collateral_per_lot).ok_or(Fault::Balance)?,
                    at.after(v.settlement_delay).ok_or(Fault::InvalidTime)?,
                )
            };

            for (id, o) in [(buy, b), (sell, s)] {
                let n = o.remaining - quantity;

                self.book
                    .replace(
                        p,
                        &old.book,
                        id,
                        o.price,
                        n,
                        if n == 0 {
                            Status::Filled
                        } else {
                            Status::Open
                        },
                    )
                    .ok_or(Fault::Exhausted)?;
            }

            l.tx.journal.offer(l.resources, seller, -quantity)?;
            l.tx.journal.transfer(l.resources, seller, buyer, quantity)?;

            let trade = Trade {
                venue,
                buy,
                sell,
                price,
                quantity,
                amount,
                fee,
                collateral,
                filled: at,
                due,
                settled: instant.then_some(at),
            };

            let id = old
                .trade_count()
                .checked_add(self.fills.len())
                .filter(|&id| id < i64::MAX as usize)
                .ok_or(Fault::Exhausted)?;

            if let Some(&Some(i)) = p.books.get(venue as usize) {
                let registers = old.registers.as_deref().ok_or(Fault::Invariant)?;

                self.services.get_or_insert_default().add_volume(registers, i, quantity)?;
            }

            self.fills.push(trade);
            self.record(at, c, Decision::Fill(id));
            self.notify(p, at, c, id, trade, None)?;

            if let Some(book) = managed {
                let first = old
                    .registers
                    .as_ref()
                    .and_then(|r| r.tape_origin)
                    .filter(|x| x.0 == at.tick)
                    .map_or(old.trade_count(), |x| x.1);

                let rank =
                    u32::try_from(id.checked_sub(first).ok_or(Fault::Invariant)?).map_err(|_| Fault::Exhausted)?;

                self.print(p, book, c, id, trade, rank)?;
            }

            if instant {
                self.record(at, c, Decision::Settled(id));
                self.notify(p, at, c, id, trade, Some(true))?;
            } else if self.scheduled.insert(venue) {
                self.notices.push(Notice {
                    delivery: c.delivery,
                    site: c.site,
                    cause: [0; 4],
                    precedence: None,
                    route: v.clearing_route,
                    at: due,
                    fields: Payload::new(),
                });
            }
        }

        if auction.is_some() && left > 0 {
            return Err(Fault::NoSolution);
        }

        Ok(())
    }
}
