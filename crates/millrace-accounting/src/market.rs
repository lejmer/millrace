//! Sparse overlays for custody and contracts. A loan has one carrying amount
//! shared by both endpoints, never two independently writable balances.
use crate::dynamics::Transaction;
use millrace_diagnostics::dynamics::Fault;
use millrace_execution_ir::dynamics::DynamicPlan;
use millrace_symbols::market::{Quote, Service};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Phase {
    #[default]
    Undrawn,
    Active,
    Defaulted,
    Closed,
    WrittenOff,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Debt {
    pub balance: i64,
    pub phase: Phase,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Stock {
    pub units: i64,
    pub offered: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Resources {
    pub positions: Vec<Stock>,
    pub supply: Vec<i64>,
    pub marks: Vec<i64>,
    pub locked: Vec<i64>,
    pub debts: Vec<Debt>,
}

impl Resources {
    pub fn new(plan: &DynamicPlan) -> Self {
        let mut supply = vec![0; plan.market.instruments.len()];

        let positions = plan
            .market
            .positions
            .iter()
            .map(|p| {
                supply[p.instrument as usize] += p.opening;

                Stock { units: p.opening, offered: 0 }
            })
            .collect();

        Self {
            positions,
            supply,
            marks: plan.market.instruments.iter().map(|i| i.mark).collect(),
            locked: vec![0; plan.accounts.len()],
            debts: vec![Debt::default(); plan.claims.len()],
        }
    }

    pub fn valuation(&self, plan: &DynamicPlan, position: u32) -> Option<i128> {
        let i = plan.market.positions.get(position as usize)?.instrument as usize;
        let price = i128::from(self.marks[i]) * i128::from(plan.market.instruments[i].multiplier);

        price.checked_mul(self.positions[position as usize].units.into())
    }

    pub fn valid(&self, p: &DynamicPlan, cash: &[i64], posted: &[bool]) -> bool {
        if self.positions.len() != p.market.positions.len()
            || self.marks.len() != p.market.instruments.len()
            || self.marks.iter().any(|&v| v < 0)
            || self.locked.len() != p.accounts.len()
            || self.debts.len() != p.claims.len()
            || posted.len() != p.claims.len()
            || cash.len() != p.accounts.len()
        {
            return false;
        }

        let mut totals = HashMap::<u32, i128>::new();

        for (i, a) in p.accounts.iter().enumerate() {
            if !(0..=cash[i]).contains(&self.locked[i]) {
                return false;
            }

            *totals.entry(a.unit).or_default() += i128::from(cash[i]) - i128::from(a.opening);
        }

        let mut supply = vec![0i64; self.marks.len()];

        for (s, x) in self.positions.iter().zip(&p.market.positions) {
            let i = x.instrument as usize;

            if !(0..=s.units).contains(&s.offered) || s.units % p.market.instruments[i].increment != 0 {
                return false;
            }

            let Some(sum) = supply[i].checked_add(s.units) else {
                return false;
            };

            supply[i] = sum;
        }

        supply == self.supply
            && totals.values().all(|&x| x == 0)
            && self.debts.iter().enumerate().all(|(i, d)| {
                (d.phase != Phase::Undrawn) == (posted[i] && p.claims[i].loan)
                    && if matches!(d.phase, Phase::Active | Phase::Defaulted) {
                        d.balance > 0
                    } else {
                        d.balance == 0
                    }
            })
    }
}

#[derive(Default)]
pub struct Journal {
    stocks: HashMap<u32, Stock>,
    received: HashMap<u32, i64>,
    supply: HashMap<u32, i64>,
    marks: HashMap<u32, i64>,
    debts: HashMap<u32, Debt>,
    locked: HashMap<u32, i64>,
    spent: HashMap<u32, i64>,
    totals: HashMap<u32, i128>,
}

impl Journal {
    pub(super) fn clear(&mut self) {
        self.stocks.clear();
        self.received.clear();
        self.supply.clear();
        self.marks.clear();
        self.debts.clear();
        self.locked.clear();
        self.spent.clear();
        self.totals.clear();
    }

    pub fn stock(&self, r: &Resources, i: u32) -> Stock {
        *self.stocks.get(&i).unwrap_or(&r.positions[i as usize])
    }

    pub fn debt(&self, r: &Resources, i: u32) -> Debt {
        *self.debts.get(&i).unwrap_or(&r.debts[i as usize])
    }

    pub fn changed_positions(&self) -> impl Iterator<Item = u32> + '_ {
        self.stocks.keys().copied()
    }

    pub(super) fn changed_locks(&self) -> impl Iterator<Item = u32> + '_ {
        self.locked.keys().copied()
    }

    pub fn locked(&self, r: &Resources, i: u32) -> i64 {
        *self.locked.get(&i).unwrap_or(&r.locked[i as usize])
    }

    pub fn free(&self, r: &Resources, cash: &[i64], i: u32) -> i64 {
        cash[i as usize] - self.locked(r, i) - self.spent.get(&i).copied().unwrap_or_default()
    }

    pub fn hold(&mut self, r: &Resources, i: u32, delta: i64) -> Result<(), Fault> {
        let next = self.locked(r, i).checked_add(delta).filter(|v| *v >= 0).ok_or(Fault::Balance)?;

        self.locked.insert(i, next);

        Ok(())
    }

    pub fn uncommitted(&self, r: &Resources, i: u32) -> i64 {
        let s = self.stock(r, i);

        s.units - s.offered - self.received.get(&i).copied().unwrap_or_default()
    }

    pub fn offer(&mut self, r: &Resources, i: u32, delta: i64) -> Result<(), Fault> {
        let mut s = self.stock(r, i);

        s.offered = s
            .offered
            .checked_add(delta)
            .filter(|v| *v >= 0 && *v <= s.units)
            .ok_or(Fault::Balance)?;

        self.stocks.insert(i, s);

        Ok(())
    }

    fn adjust(&mut self, r: &Resources, i: u32, delta: i64) -> Result<(), Fault> {
        let mut s = self.stock(r, i);

        s.units = s.units.checked_add(delta).filter(|v| *v >= s.offered).ok_or(Fault::Balance)?;

        if delta > 0 {
            *self.received.entry(i).or_default() += delta;
        }

        self.stocks.insert(i, s);

        Ok(())
    }

    pub fn transfer(&mut self, r: &Resources, from: u32, to: u32, quantity: i64) -> Result<(), Fault> {
        self.adjust(r, from, -quantity)?;

        self.adjust(r, to, quantity)
    }

    pub fn supply(&mut self, r: &Resources, position: u32, instrument: u32, delta: i64) -> Result<(), Fault> {
        let amount = self.supply.entry(instrument).or_insert(r.supply[instrument as usize]);

        *amount = amount.checked_add(delta).filter(|v| *v >= 0).ok_or(Fault::Balance)?;

        self.adjust(r, position, delta)
    }

    pub fn mark(&mut self, i: u32, price: i64) -> Result<(), Fault> {
        if price < 0 || self.marks.insert(i, price).is_some() {
            return Err(Fault::Conflict);
        }

        Ok(())
    }

    pub(super) fn transition(&mut self, i: u32, d: Debt) -> Result<(), Fault> {
        if self.debts.insert(i, d).is_some() {
            return Err(Fault::Conflict);
        }

        Ok(())
    }

    pub(super) fn reconcile(
        &mut self,
        p: &DynamicPlan,
        r: &Resources,
        cash: &[i64],
        changes: &HashMap<u32, i128>,
    ) -> Result<(), Fault> {
        for (&a, &delta) in changes {
            let next = i64::try_from(i128::from(cash[a as usize]) + delta).map_err(|_| Fault::Balance)?;

            if next < self.locked(r, a) {
                return Err(Fault::Balance);
            }

            *self.totals.entry(p.accounts[a as usize].unit).or_default() += delta;
        }

        if self.totals.values().any(|&x| x != 0) || self.locked.iter().any(|(&i, &x)| x > cash[i as usize]) {
            return Err(Fault::Invariant);
        }

        self.totals.clear();

        for (&i, s) in &self.stocks {
            let id = p.market.positions[i as usize].instrument;

            if s.units % p.market.instruments[id as usize].increment != 0 {
                return Err(Fault::Instrument);
            }

            *self.totals.entry(id).or_default() += i128::from(s.units - r.positions[i as usize].units);
        }

        for (&i, &q) in &self.supply {
            *self.totals.entry(i).or_default() -= i128::from(q - r.supply[i as usize]);
        }

        if self.totals.values().any(|&x| x != 0) {
            return Err(Fault::Invariant);
        }

        Ok(())
    }

    pub(super) fn commit(&self, r: &mut Resources) {
        for (&i, &v) in &self.stocks {
            r.positions[i as usize] = v
        }

        for (&i, &v) in &self.supply {
            r.supply[i as usize] = v
        }

        for (&i, &v) in &self.marks {
            r.marks[i as usize] = v
        }

        for (&i, &v) in &self.locked {
            r.locked[i as usize] = v
        }

        for (&i, &v) in &self.debts {
            r.debts[i as usize] = v
        }
    }
}

impl Transaction {
    /// Reserve gross or net debits separately from the reconciled cash delta.
    pub fn post(&mut self, account: u32, delta: i128, reserve: i64) -> Result<(), Fault> {
        let spent = self.journal.spent.entry(account).or_default();

        *spent = spent.checked_add(reserve).filter(|_| reserve >= 0).ok_or(Fault::Balance)?;
        *self.changes.entry(account).or_default() += delta;

        Ok(())
    }

    pub(crate) fn pay(&mut self, from: u32, to: u32, amount: i64) -> Result<(), Fault> {
        self.post(from, -i128::from(amount), amount)?;

        self.post(to, amount.into(), 0)
    }
}

/// A view of the committed ledger and the shared candidate at one economic instant.
pub struct Ledger<'a> {
    pub plan: &'a DynamicPlan,
    pub resources: &'a Resources,
    pub cash: &'a [i64],
    pub tx: &'a mut Transaction,
    pub tick: u64,
}

impl Ledger<'_> {
    pub fn authorize(&self, i: u32) -> Result<(), Fault> {
        self.plan.market.live(i, self.tick).then_some(()).ok_or(Fault::Provider)
    }

    pub fn free(&self, i: u32) -> i64 {
        self.tx.journal.free(self.resources, self.cash, i)
    }

    pub fn service(&mut self, id: u32, op: Service, amount: Option<i64>) -> Result<bool, Fault> {
        let claim = &self.plan.claims[id as usize];

        // The debt itself authorizes discharge by its original parties.
        // Increasing exposure still requires both grants.
        if matches!(op, Service::Interest { .. }) {
            self.authorize(claim.from)?;
            self.authorize(claim.to)?;
        }

        let mut debt = self.resources.debts[id as usize];

        match (debt.phase, op) {
            (Phase::Active, Service::Interest { basis_points }) => {
                let interest = i128::from(debt.balance) * i128::from(basis_points);

                if interest % 10000 != 0 {
                    return Err(Fault::Balance);
                }

                debt.balance =
                    i64::try_from(i128::from(debt.balance) + interest / 10000).map_err(|_| Fault::Balance)?;
            }
            (Phase::Active, Service::Default) => debt.phase = Phase::Defaulted,
            (Phase::Defaulted, Service::WriteOff) => {
                debt.phase = Phase::WrittenOff;

                debt.balance = 0
            }
            (Phase::Active, Service::Repay) | (Phase::Defaulted, Service::Recover) => {
                let amount = amount.ok_or(Fault::Type)?;

                if amount <= 0 || amount > debt.balance || amount > self.free(claim.to) {
                    return Ok(false);
                }

                self.tx.pay(claim.to, claim.from, amount)?;
                debt.balance -= amount;

                if debt.balance == 0 {
                    debt.phase = Phase::Closed
                }
            }
            _ => return Err(Fault::ContractState),
        }

        self.tx.journal.transition(id, debt)?;

        Ok(true)
    }

    pub fn convert(&mut self, q: Quote, from: u32, to: u32, amount: i64) -> Result<Option<i64>, Fault> {
        for a in [from, to, q.base_account, q.terms_account] {
            self.authorize(a)?
        }

        if !(q.from..q.until).contains(&self.tick) {
            return Err(Fault::Quote);
        }

        let product = i128::from(amount) * i128::from(q.numerator);

        if amount <= 0 || amount % q.increment != 0 || product % i128::from(q.denominator) != 0 {
            return Err(Fault::Quote);
        }

        let converted = i64::try_from(product / i128::from(q.denominator)).map_err(|_| Fault::Balance)?;

        if amount > self.free(from) || converted > self.free(q.terms_account) {
            return Ok(None);
        }

        self.tx.pay(from, q.base_account, amount)?;
        self.tx.pay(q.terms_account, to, converted)?;

        Ok(Some(converted))
    }
}
