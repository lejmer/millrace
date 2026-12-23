use millrace_core::{AccountId, ClaimId, DeliveryId, InstanceId, OccurrenceId};
use millrace_execution_ir::{AccountSlot, ClaimSlot, DeliverySlot, RequestPlan, SettlementPlan};
use millrace_symbols::LogicalInstant;
use std::{error::Error, fmt};

use crate::OpeningBalances;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettlementStatus {
    Paid,
    InsufficientFunds,
    DuplicateRequest,
    AlreadySettled,
}

/// Privileged decision for one delivery. Only a paid claim can issue a notice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SettlementOutcome {
    pub delivery: DeliveryId,
    pub occurrence: OccurrenceId,
    pub claim: ClaimId,
    pub status: SettlementStatus,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PostingError {
    BalanceOverflow(AccountId),
    NegativeBalance(AccountId),
    Unbalanced,
    InvalidNoticeTime {
        claim: ClaimId,
        settlement: LogicalInstant,
        available: LogicalInstant,
    },
}

impl fmt::Display for PostingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "settlement failed {self:?}")
    }
}
impl Error for PostingError {}

pub struct Ledger<'plan> {
    plan: &'plan SettlementPlan,
    balances: Vec<i64>,
    // A settled claim points to the exact request that discharged it.
    settled: Vec<Option<DeliverySlot>>,
    cursor: usize,
    // Scratch. Reconcile signed deltas into absolute replacement values in place.
    changes: Vec<(AccountSlot, i64)>,
    paid: Vec<RequestPlan>,
}

impl<'plan> Ledger<'plan> {
    pub fn new(opening: &OpeningBalances<'plan>) -> Self {
        let plan = opening.plan();
        Self {
            plan,
            balances: opening.balances().to_vec(),
            settled: vec![None; plan.claims().len()],
            cursor: 0,
            changes: Vec::with_capacity(2 * plan.max_requests()),
            paid: Vec::with_capacity(plan.max_requests()),
        }
    }

    pub fn balance(&self, reader: InstanceId, id: AccountId) -> Option<i64> {
        let slot = self.plan.account_slot(id)?.index();
        if reader == self.plan.owner()
            || self.plan.accounts()[slot]
                .reader
                .is_some_and(|s| self.plan.tables().readers[s.index()] == reader)
        {
            Some(self.balances[slot])
        } else {
            None
        }
    }

    pub fn settled_at(&self, id: ClaimId) -> Option<LogicalInstant> {
        self.settled_at_slot(self.plan.claim_slot(id)?)
    }

    /// Privileged lookup for a claim slot in this plan revision.
    pub fn settled_at_slot(&self, slot: ClaimSlot) -> Option<LogicalInstant> {
        let delivery = self.settled.get(slot.index()).copied().flatten()?;
        Some(self.plan.schedule().deliveries()[delivery.index()].available)
    }

    pub fn outstanding(&self, id: ClaimId) -> Option<i64> {
        let slot = self.plan.claim_slot(id)?.index();
        if self.settled[slot].is_some() {
            return Some(0);
        }
        Some(self.plan.claims()[slot].amount_minor)
    }

    /// Requests are grouped by payer, then priority, then identical claim.
    /// No incoming credit is spendable until the next logical instant.
    #[inline]
    pub fn stage(
        &mut self,
        at: LogicalInstant,
        outcomes: &mut Vec<SettlementOutcome>,
    ) -> Result<Postings<'_, 'plan>, PostingError> {
        self.changes.clear();
        self.paid.clear();
        outcomes.clear();
        let mut payer = None;
        let mut previous = None;
        let mut remaining = 0;
        let calendar = self.plan.schedule().deliveries();
        for request in &self.plan.requests()[self.cursor..] {
            let delivery = &calendar[request.delivery.index()];
            if delivery.available != at {
                break;
            }
            let slot = request.claim;
            let claim = &self.plan.claims()[slot.index()];
            if payer != Some(claim.payer) {
                payer = Some(claim.payer);
                remaining = self.balances[claim.payer.index()];
            }
            let status = if self.settled[slot.index()].is_some() {
                SettlementStatus::AlreadySettled
            } else if previous == Some(slot) {
                SettlementStatus::DuplicateRequest
            } else if remaining < claim.amount_minor {
                SettlementStatus::InsufficientFunds
            } else {
                if let Some(notice) = claim.notice.map(|s| &self.plan.tables().notices[s.index()])
                    && notice.available() <= at
                {
                    return Err(PostingError::InvalidNoticeTime {
                        claim: claim.id,
                        settlement: at,
                        available: notice.available(),
                    });
                }
                remaining -= claim.amount_minor;
                self.changes.push((claim.payer, -claim.amount_minor));
                self.changes.push((claim.payee, claim.amount_minor));
                self.paid.push(*request);
                SettlementStatus::Paid
            };
            previous = Some(slot);
            outcomes.push(SettlementOutcome {
                delivery: delivery.id,
                occurrence: delivery.occurrence,
                claim: claim.id,
                status,
            });
        }
        if !self.paid.is_empty() {
            self.reconcile()?;
        }
        Ok(Postings {
            ledger: self,
            count: outcomes.len(),
        })
    }

    fn reconcile(&mut self) -> Result<(), PostingError> {
        self.changes.sort_unstable_by_key(|&(slot, _)| slot);
        let mut read = 0;
        let mut write = 0;
        let mut net = 0_i128;
        while read < self.changes.len() {
            let slot = self.changes[read].0;
            let mut delta = 0_i128;
            while read < self.changes.len() && self.changes[read].0 == slot {
                delta += i128::from(self.changes[read].1);
                read += 1;
            }
            net += delta;
            let total = i128::from(self.balances[slot.index()]) + delta;
            let id = self.plan.accounts()[slot.index()].id;
            if total < 0 {
                return Err(PostingError::NegativeBalance(id));
            }
            let balance = i64::try_from(total).map_err(|_| PostingError::BalanceOverflow(id))?;
            self.changes[write] = (slot, balance);
            write += 1;
        }
        self.changes.truncate(write);
        if net != 0 {
            return Err(PostingError::Unbalanced);
        }
        Ok(())
    }
}

/// A checked write set. Only the scheduler decides whether to publish it.
#[must_use]
pub struct Postings<'run, 'plan> {
    ledger: &'run mut Ledger<'plan>,
    count: usize,
}

impl<'run, 'plan> Postings<'run, 'plan> {
    /// The committed pre-state, including the requests behind earlier notices.
    pub fn ledger(&self) -> &Ledger<'plan> {
        self.ledger
    }

    pub fn balance(&self, reader: InstanceId, id: AccountId) -> Option<i64> {
        self.ledger.balance(reader, id)
    }

    pub fn accounts_touched(&self) -> usize {
        self.ledger.changes.len()
    }

    pub fn paid(&self) -> &[RequestPlan] {
        &self.ledger.paid
    }

    #[inline]
    pub fn commit(self) -> &'run Ledger<'plan> {
        for &(slot, balance) in &self.ledger.changes {
            self.ledger.balances[slot.index()] = balance;
        }
        for request in &self.ledger.paid {
            self.ledger.settled[request.claim.index()] = Some(request.delivery);
        }
        self.ledger.cursor += self.count;
        self.ledger
    }
}
