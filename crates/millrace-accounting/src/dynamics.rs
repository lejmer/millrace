//! One sparse, reusable transaction. Credits cannot finance debits in the same snapshot.
use crate::market::{Debt, Journal, Phase, Resources};
use millrace_diagnostics::dynamics::Fault;
use millrace_execution_ir::dynamics::DynamicPlan;
use millrace_expression_ir::dynamics::Posting;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub struct Request {
    pub site: u32,
    pub owner: u32,
    pub delivery: u64,
    pub from: u32,
    pub to: u32,
    pub unit: u32,
    pub amount: i64,
    pub posting: Posting,
    pub priority: Option<u32>,
    pub notice: Option<(u32, u64)>,
    pub accepted: bool,
}

#[derive(Default)]
pub struct Transaction {
    pub requests: Vec<Request>,
    pub current: Option<u64>,
    pub journal: Journal,
    pub(super) changes: HashMap<u32, i128>,
    claims: HashMap<u32, bool>,
}

impl Transaction {
    pub fn clear(&mut self) {
        self.current = None;
        self.requests.clear();
        self.changes.clear();
        self.claims.clear();
        self.journal.clear();
    }

    pub fn resolve(
        &mut self,
        plan: &DynamicPlan,
        cash: &[i64],
        posted: &[bool],
        resources: &Resources,
        tick: u64,
    ) -> Result<(), Fault> {
        self.requests.sort_unstable_by_key(|r| (r.from, r.priority, r.delivery));

        for group in self.requests.chunk_by_mut(|a, b| a.from == b.from) {
            self.current = Some(group[0].delivery);

            let from = group[0].from;
            let source = plan.accounts.get(from as usize).ok_or(Fault::Missing)?;
            let mut available = self.journal.free(resources, cash, from);
            let demand = group.iter().map(|r| i128::from(r.amount)).sum::<i128>();

            if group.len() > 1
                && demand > i128::from(available)
                && (group[0].priority.is_none() || group.windows(2).any(|p| p[0].priority == p[1].priority))
            {
                return Err(Fault::Conflict);
            }

            for r in group {
                self.current = Some(r.delivery);

                // Opening obligations are pinned to their original endpoints,
                // amount and debit authority. The matching checks below still apply.
                let authority_tick = if matches!(r.posting, Posting::Settle(_)) {
                    plan.start
                } else {
                    tick
                };

                if !plan.market.live(r.from, authority_tick) || !plan.market.live(r.to, authority_tick) {
                    return Err(Fault::Provider);
                }

                if r.from == r.to
                    || r.amount <= 0
                    || r.unit != source.unit
                    || plan.accounts.get(r.to as usize).is_none_or(|a| a.unit != r.unit)
                {
                    return Err(Fault::Balance);
                }

                if r.owner != source.owner && !source.delegates.contains(&r.owner) {
                    return Err(Fault::Access);
                }

                r.accepted = r.amount <= available;

                if let Posting::Advance(i) | Posting::Settle(i) = r.posting {
                    let claim = plan.claims.get(i as usize).ok_or(Fault::Missing)?;

                    if (claim.from, claim.to, claim.amount, claim.loan)
                        != (r.from, r.to, r.amount, matches!(r.posting, Posting::Advance(_)))
                    {
                        return Err(Fault::Invariant);
                    }

                    if r.accepted && claim.loan {
                        self.journal.transition(i, Debt { balance: r.amount, phase: Phase::Active })?;
                    }

                    if posted[i as usize] || self.claims.insert(i, r.accepted).is_some() {
                        return Err(Fault::Duplicate);
                    }
                }

                if r.accepted {
                    available -= r.amount;
                    *self.changes.entry(r.from).or_default() -= i128::from(r.amount);
                    *self.changes.entry(r.to).or_default() += i128::from(r.amount);
                }
            }
        }

        self.current = None;

        self.journal.reconcile(plan, resources, cash, &self.changes)
    }

    /// Sparse candidate set for coefficients that read posted or available cash.
    pub fn affected_accounts(&self) -> impl Iterator<Item = u32> + '_ {
        self.changes.keys().copied().chain(self.journal.changed_locks())
    }

    pub fn balance(&self, cash: &[i64], i: u32) -> i64 {
        (i128::from(cash[i as usize]) + self.changes.get(&i).copied().unwrap_or_default()) as i64
    }

    pub fn commit(&self, cash: &mut [i64], posted: &mut [bool], resources: &mut Resources) {
        self.journal.commit(resources);

        for &i in self.changes.keys() {
            cash[i as usize] = self.balance(cash, i);
        }

        for (&i, &accepted) in &self.claims {
            posted[i as usize] = accepted;
        }
    }
}
