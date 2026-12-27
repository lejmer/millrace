//! Live contracts and service journals. A desk can make one FIFO
//! transition per batch. Only a touched prefix is visited or changed.
use crate::market::Ledger;
use millrace_diagnostics::dynamics::Fault;
use millrace_symbols::institutions::{Endpoint, Institutions};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

mod credit;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub generation: i64,
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loan {
    pub serial: i64,
    pub generation: i64,
    pub principal: i64,
    pub defaulted: bool,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub issued: i64,
    pub outstanding: i64,
    pub loans: VecDeque<Loan>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Production {
    pub last_shift: Option<u64>,
    pub shifts: u64,
    pub sold: i64,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registers {
    pub members: Vec<Member>,
    pub lines: Vec<Line>,
    pub production: Vec<Production>,
    pub volume: Vec<i64>,
    /// First global fill ID of the current tick, for ordered tape reports.
    pub tape_origin: Option<(u64, usize)>,
}

impl Registers {
    pub fn new(p: &Institutions) -> Option<Box<Self>> {
        if p.mandates.is_empty() && p.books.is_empty() {
            return None;
        }

        Some(Box::new(Self {
            tape_origin: None,
            members: p
                .mandates
                .iter()
                .map(|m| Member { generation: i64::from(m.active), active: m.active })
                .collect(),
            lines: (0..p.desks.len()).map(|_| Line::default()).collect(),
            volume: vec![0; p.books.len()],
            production: vec![Production::default(); p.shops.len()],
        }))
    }

    pub fn valid(&self, p: &Institutions) -> bool {
        self.members.len() == p.mandates.len()
            && self
                .members
                .iter()
                .zip(&p.mandates)
                .all(|(m, p)| m.generation >= i64::from(m.active || p.active))
            && self.volume.len() == p.books.len()
            && self.volume.iter().all(|v| *v >= 0)
            && self.lines.len() == p.desks.len()
            && self.production.len() == p.shops.len()
            && self
                .production
                .iter()
                .all(|v| v.sold >= 0 && (v.shifts > 0) == v.last_shift.is_some())
            && self.lines.iter().zip(&p.desks).all(|(l, d)| {
                let mut last = 0;

                l.issued >= 0
                    && l.loans.len() <= d.capacity as usize
                    && (0..=d.ceiling).contains(&l.outstanding)
                    && l.loans.iter().all(|loan| {
                        let prev = last;

                        last = loan.serial;

                        prev < last
                            && last <= l.issued
                            && loan.principal > 0
                            && (1..=self.members[d.borrower as usize].generation).contains(&loan.generation)
                    })
                    && l.loans.iter().map(|x| i128::from(x.principal)).sum::<i128>() == i128::from(l.outstanding)
            })
    }
}

/// Serial zero denotes no claim. Amount and quantity are positive magnitudes.
/// The endpoint determines the direction of cash, title and liability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub endpoint: Endpoint,
    pub generation: i64,
    pub serial: i64,
    pub amount: i64,
    pub quantity: i64,
    pub accepted: bool,
}

impl Receipt {
    pub fn request(endpoint: Endpoint, generation: i64) -> Self {
        Self {
            endpoint,
            generation,
            serial: 0,
            amount: 0,
            quantity: 0,
            accepted: false,
        }
    }
}

#[derive(Default)]
pub struct Changes {
    members: HashMap<u32, Member>,
    lines: HashMap<u32, credit::Edit>,
    shops: HashMap<u32, Production>,
    volumes: HashMap<u32, i64>,
    debits: HashSet<(u32, u32)>,
    sales: HashSet<(u32, u32)>,
}

impl Changes {
    /// Unrelated debit accounts can use the same rank. Competing
    /// purchasers must also disambiguate claims on the same inventory.
    pub fn admit(&mut self, terms: &Institutions, endpoint: Endpoint, rank: u32) -> Result<(), Fault> {
        use Endpoint::*;

        let debtor = match endpoint {
            Borrow(i) => terms.desks[i as usize].lender,
            RepayAvailable(i) | Recover(i) => terms.mandates[terms.desks[i as usize].borrower as usize].account,
            Hire(i) => terms.mandates[terms.shops[i as usize].producer as usize].account,
            Purchase(i) => {
                let w = terms.shops[i as usize];

                if !self.sales.insert((rank, w.position)) {
                    return Err(Fault::Conflict);
                }

                w.worker
            }
            _ => return Ok(()),
        };

        self.debits.insert((rank, debtor)).then_some(()).ok_or(Fault::Conflict)
    }

    pub fn add_volume(&mut self, r: &Registers, i: u32, quantity: i64) -> Result<(), Fault> {
        let v = self.volumes.entry(i).or_insert(r.volume[i as usize]);

        *v = v.checked_add(quantity).ok_or(Fault::Balance)?;

        Ok(())
    }

    pub fn volume(&self, i: u32) -> Option<i64> {
        self.volumes.get(&i).copied()
    }

    pub fn generation(&self, i: u32) -> Option<i64> {
        self.members.get(&i).map(|m| m.generation)
    }

    pub fn principal(&self, i: u32) -> Option<i64> {
        self.lines.get(&i).map(|l| l.outstanding)
    }

    pub fn sold(&self, i: u32) -> Option<i64> {
        self.shops.get(&i).map(|s| s.sold)
    }

    pub fn reset(&mut self) {
        self.members.clear();
        self.lines.clear();
        self.shops.clear();
        self.volumes.clear();
        self.debits.clear();
        self.sales.clear();
    }

    pub fn commit(&mut self, r: &mut Registers) {
        for (i, v) in self.volumes.drain() {
            r.volume[i as usize] = v;
        }

        for (i, m) in self.members.drain() {
            r.members[i as usize] = m;
        }

        for (i, e) in self.lines.drain() {
            e.apply(&mut r.lines[i as usize]);
        }

        for (i, s) in self.shops.drain() {
            r.production[i as usize] = s;
        }
    }

    pub fn active(&self, r: &Registers, i: u32, generation: i64) -> bool {
        let m = r.members[i as usize];

        m.active && generation == m.generation && !self.members.contains_key(&i)
    }

    pub fn membership(&mut self, l: &Ledger<'_>, r: &Registers, mut result: Receipt) -> Result<Receipt, Fault> {
        let i = result.endpoint.index();
        let mut m = r.members[i as usize];
        let enter = matches!(result.endpoint, Endpoint::Enter(_));

        if self.members.contains_key(&i) {
            return Err(Fault::Conflict);
        }

        if m.generation != result.generation || enter == m.active {
            return Ok(result);
        }

        m.active = !matches!(result.endpoint, Endpoint::Exit(_));

        if m.active {
            l.authorize(l.plan.market.institutions.mandates[i as usize].account)?;
            m.generation = m.generation.checked_add(1).ok_or(Fault::Exhausted)?;
        }

        self.members.insert(i, m);
        result.accepted = true;

        Ok(result)
    }

    pub fn goods(
        &mut self,
        l: &mut Ledger<'_>,
        r: &Registers,
        mut result: Receipt,
        limit: i64,
    ) -> Result<Receipt, Fault> {
        let p = &l.plan.market;
        let i = result.endpoint.index();
        let w = p.institutions.shops[i as usize];

        if !self.active(r, w.producer, result.generation) {
            return Ok(result);
        }

        let stock = p.positions[w.position as usize];
        let instrument = p.instruments[stock.instrument as usize];

        l.authorize(stock.account)?;
        l.authorize(w.worker)?;

        let progress = self.shops.entry(i).or_insert(r.production[i as usize]);

        if matches!(result.endpoint, Endpoint::Hire(_)) {
            let period = (l.tick - l.plan.start) / w.period;

            if result.quantity <= 0 || result.quantity % instrument.increment != 0 {
                return Err(Fault::Instrument);
            }

            if result.quantity > w.product {
                return Ok(result);
            }

            result.amount = w.wage;

            if progress.last_shift == Some(period) || l.free(stock.account) < w.wage {
                return Ok(result);
            }

            l.tx.pay(stock.account, w.worker, w.wage)?;

            l.tx.journal
                .supply(l.resources, w.position, stock.instrument, result.quantity)?;

            progress.last_shift = Some(period);
            progress.shifts = progress.shifts.checked_add(1).ok_or(Fault::Exhausted)?;
        } else {
            let n = result.quantity;

            if n <= 0 || n % instrument.increment != 0 || limit <= 0 {
                return Err(Fault::Instrument);
            }

            result.amount = n
                .checked_mul(w.price)
                .and_then(|v| v.checked_mul(instrument.multiplier))
                .ok_or(Fault::Balance)?;

            if limit < w.price
                || l.free(w.worker) < result.amount
                || l.tx.journal.uncommitted(l.resources, w.position) < n
            {
                return Ok(result);
            }

            l.tx.pay(w.worker, stock.account, result.amount)?;

            // Title passes to the household and is consumed at the counter.
            l.tx.journal.supply(l.resources, w.position, stock.instrument, -n)?;
            progress.sold = progress.sold.checked_add(n).ok_or(Fault::Exhausted)?;
        }

        result.accepted = true;

        Ok(result)
    }
}
