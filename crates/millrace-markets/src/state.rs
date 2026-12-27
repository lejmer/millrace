use crate::book::{Book, Status};
use millrace_accounting::{
    institutions::{Receipt, Registers},
    market::Resources,
};
use millrace_execution_ir::market::MarketPlan;
use millrace_symbols::{
    dynamics::Time,
    market::{Service, Side},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trade {
    pub venue: u32,
    pub buy: u32,
    pub sell: u32,
    pub price: i64,
    pub quantity: i64,
    pub amount: i64,
    pub fee: i64,
    pub collateral: i64,
    pub filled: Time,
    pub due: Time,
    pub settled: Option<Time>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    Session,
    Tick,
    Lot,
    Status,
    Inventory,
    Collateral,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Decision {
    Institution(Receipt),
    Supply {
        position: u32,
        delta: i64,
        accepted: bool,
    },
    Move {
        from: u32,
        to: u32,
        quantity: i64,
        accepted: bool,
    },
    Mark {
        instrument: u32,
        price: i64,
    },
    Contract {
        claim: u32,
        operation: Service,
        accepted: bool,
        balance: i64,
    },
    Conversion {
        quote: u32,
        amount: i64,
        received: Option<i64>,
    },
    Order {
        ticket: u32,
        quantity: i64,
        limit: i64,
        amend: bool,
        refusal: Option<Refusal>,
    },
    Withdrawal {
        ticket: u32,
        accepted: bool,
    },
    SelfTradePrevented {
        ticket: u32,
    },
    Fill(usize),
    Settled(usize),
    Shortfall {
        venue: u32,
        account: u32,
        missing: i64,
    },
    Deferred(usize),
    Solution {
        problem: u32,
        values: std::ops::Range<usize>,
        visited: u64,
        fallback: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub at: Time,
    pub delivery: u64,
    pub site: u32,
    pub decision: Decision,
}

/// Stable fill IDs are independent of physical storage and settlement order.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Outstanding {
    next: usize,
    live: BTreeMap<usize, Trade>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct State {
    pub book: Book,
    pub registers: Option<Box<Registers>>,
    /// Full-retention rows only. Use Run::trades for a retention-independent scan.
    pub trades: Vec<Trade>,
    // Encoded alongside the archive seals in the extended checkpoint only.
    #[serde(skip)]
    outstanding: Option<Box<Outstanding>>,
    pub events: Vec<Event>,
    pub solutions: Vec<i64>,
    pub(super) latest: Vec<Option<usize>>,
    pub(super) by_venue: Vec<VecDeque<usize>>,
    pub(super) cursor: Vec<usize>,
}

impl State {
    pub fn new(p: &MarketPlan) -> Self {
        Self {
            book: Book::new(p),
            registers: Registers::new(&p.institutions),
            trades: Vec::new(),
            outstanding: None,
            events: Vec::new(),
            solutions: Vec::new(),
            latest: vec![None; p.problems.len()],
            by_venue: vec![VecDeque::new(); p.venues.len()],
            cursor: vec![0; p.venues.len()],
        }
    }

    /// Selected by the runtime only when a trade archive is attached.
    pub fn attach_outstanding(&mut self, live: Box<Outstanding>) {
        self.outstanding = Some(live);
    }

    pub fn outstanding(&self) -> Option<&Outstanding> {
        self.outstanding.as_deref()
    }

    pub fn trade_count(&self) -> usize {
        self.outstanding.as_ref().map_or(self.trades.len(), |o| o.next)
    }

    pub fn resident_count(&self) -> usize {
        self.outstanding.as_ref().map_or(self.trades.len(), |o| o.live.len())
    }

    pub fn resident(&self, id: usize) -> Option<&Trade> {
        match &self.outstanding {
            None => self.trades.get(id),
            Some(o) => o.live.get(&id),
        }
    }

    pub(super) fn fill(&mut self, trade: Trade) {
        let id = self.trade_count();

        if trade.settled.is_some() {
            if let Some(o) = &mut self.outstanding {
                o.next += 1;
                return;
            }

            self.cursor[trade.venue as usize] += 1;
        }

        self.by_venue[trade.venue as usize].push_back(id);

        if let Some(o) = &mut self.outstanding {
            o.live.insert(id, trade);
            o.next += 1;
        } else {
            self.trades.push(trade);
        }
    }

    pub(super) fn settle(&mut self, venue: usize, end: usize, at: Time) {
        let ids = &mut self.by_venue[venue];

        if let Some(o) = &mut self.outstanding {
            for id in ids.drain(..end) {
                o.live.remove(&id);
            }
        } else {
            for &id in ids.range(self.cursor[venue]..end) {
                self.trades[id].settled = Some(at);
            }

            self.cursor[venue] = end;
        }
    }

    /// Compare the committed facts at this event, including indirect
    /// values. Later settlement cannot retroactively change a fill.
    pub fn same_event(&self, other: &Self, index: usize) -> bool {
        let Some(event) = self.events.get(index) else {
            return false;
        };

        if other.events.get(index) != Some(event) {
            return false;
        }

        match &event.decision {
            Decision::Solution { values, .. } => self.solutions[values.clone()] == other.solutions[values.clone()],
            Decision::Fill(i) | Decision::Deferred(i) | Decision::Settled(i) => {
                let mut a = self.trades[*i];
                let mut b = other.trades[*i];

                if !matches!(event.decision, Decision::Settled(_)) {
                    a.settled = None;
                    b.settled = None;
                }

                a == b
            }
            _ => true,
        }
    }

    pub fn solution(&self, problem: u32) -> Option<&[i64]> {
        let id = (*self.latest.get(problem as usize)?)?;

        match &self.events.get(id)?.decision {
            Decision::Solution { problem: id, values, .. } if *id == problem => self.solutions.get(values.clone()),
            _ => None,
        }
    }

    /// The seller receivable and buyer payable share the same record.
    pub fn unsettled(&self, venue: u32) -> impl Iterator<Item = (usize, &Trade)> {
        let i = venue as usize;

        self.by_venue[i]
            .range(self.cursor[i]..)
            .map(|&id| (id, self.resident(id).expect("live trade")))
    }

    pub fn valid(&self, p: &MarketPlan, r: &Resources) -> bool {
        if !self.registers.as_ref().map_or_else(
            || p.institutions.mandates.is_empty() && p.institutions.books.is_empty(),
            |r| r.valid(&p.institutions),
        ) || !self.book.valid(p)
            || self.latest.len() != p.problems.len()
            || self.by_venue.len() != p.venues.len()
            || self.cursor.len() != p.venues.len()
        {
            return false;
        }

        if let Some(registers) = &self.registers {
            if registers.tape_origin.is_some_and(|(_, id)| id >= self.trade_count()) {
                return false;
            }

            for (m, terms) in registers.members.iter().zip(&p.institutions.mandates) {
                if !m.active
                    && let Some(ids) = terms.tickets
                    && ids.iter().any(|&i| self.book.orders[i as usize].status == Status::Open)
                {
                    return false;
                }
            }
        }

        if let Some(o) = &self.outstanding
            && (!self.trades.is_empty()
                || self.cursor.iter().any(|&v| v != 0)
                || o.next > i64::MAX as usize
                || o.live.last_key_value().is_some_and(|(&id, _)| id >= o.next)
                || self.events.iter().any(|e| !matches!(e.decision, Decision::Solution { .. })))
        {
            return false;
        }

        for (i, key) in self.latest.iter().enumerate() {
            if key.is_some()
                && !self
                    .solution(i as u32)
                    .is_some_and(|x| millrace_numerics::market::feasible(&p.problems[i], x))
            {
                return false;
            }
        }

        let mut held = vec![0i128; r.locked.len()];
        let mut offered = vec![0i128; r.positions.len()];

        for (o, t) in self.book.orders.iter().zip(&p.tickets) {
            if o.status != Status::Open {
                continue;
            }

            let v = &p.venues[t.venue as usize];

            if o.price % v.tick != 0 || o.remaining % v.lot != 0 {
                return false;
            }

            match t.side {
                Side::Sell => offered[t.position as usize] += i128::from(o.remaining),
                Side::Buy => {
                    held[p.positions[t.position as usize].account as usize] += if p.book(t.venue).is_some() {
                        i128::from(o.remaining) * i128::from(o.price)
                    } else {
                        i128::from(o.remaining / v.lot) * i128::from(v.collateral_per_lot)
                    }
                }
            }
        }

        let mut count = 0;

        for (i, ids) in self.by_venue.iter().enumerate() {
            if self.cursor[i] > ids.len() || ids.iter().zip(ids.iter().skip(1)).any(|(a, b)| a >= b) {
                return false;
            }

            let mut volume = 0_i128;

            for (j, &id) in ids.iter().enumerate() {
                let Some(t) = self.resident(id) else {
                    return false;
                };

                let (Some(b), Some(s)) = (p.tickets.get(t.buy as usize), p.tickets.get(t.sell as usize)) else {
                    return false;
                };

                if t.venue as usize != i
                    || b.side != Side::Buy
                    || s.side != Side::Sell
                    || b.venue != t.venue
                    || s.venue != t.venue
                    || t.settled.is_some() != (j < self.cursor[i])
                    || t.settled.is_some_and(|at| at < t.due)
                {
                    return false;
                }

                let v = &p.venues[i];
                let mult = p.instruments[v.instrument as usize].multiplier;

                if !p.live(p.positions[b.position as usize].account, t.filled.tick)
                    || !p.live(p.positions[s.position as usize].account, t.filled.tick)
                    || !p.live(v.fee_account, t.filled.tick)
                    || t.quantity <= 0
                    || t.quantity % v.lot != 0
                    || t.price <= 0
                    || t.price % v.tick != 0
                    || if p.book(t.venue).is_some() && v.settlement_delay == 0 {
                        t.filled != t.due || t.settled != Some(t.filled)
                    } else {
                        t.filled.after(v.settlement_delay) != Some(t.due)
                    }
                    || t.quantity.checked_mul(t.price).and_then(|n| n.checked_mul(mult)) != Some(t.amount)
                    || (t.quantity / v.lot).checked_mul(v.fee_per_lot) != Some(t.fee)
                    || if p.book(t.venue).is_some() {
                        t.amount != t.collateral
                    } else {
                        (t.quantity / v.lot).checked_mul(v.collateral_per_lot) != Some(t.collateral)
                    }
                {
                    return false;
                }

                if t.settled.is_none() {
                    held[p.positions[b.position as usize].account as usize] += i128::from(t.collateral)
                }

                volume += i128::from(t.quantity);
                count += 1;
            }

            if let Some(&Some(book)) = p.books.get(i) {
                let total = i128::from(self.registers.as_ref().unwrap().volume[book as usize]);

                if total < volume || self.outstanding.is_none() && total != volume {
                    return false;
                }
            }
        }

        count == self.resident_count()
            && held.iter().zip(&r.locked).all(|(&x, &y)| x == i128::from(y))
            && offered.iter().zip(&r.positions).all(|(&x, y)| x == i128::from(y.offered))
    }
}
