use millrace_core::{AccountId, ClaimId, DeliveryId, InstanceId, OccurrenceId};
use millrace_execution_ir::{AccountSlot, ClaimSlot, SettlementPlan};
use millrace_symbols::LogicalInstant;
use std::{error::Error, fmt};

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
    settled: Vec<Option<LogicalInstant>>,
    cursor: usize,
    // Scratch. Reconcile signed deltas into absolute replacement values in place.
    changes: Vec<(AccountSlot, i64)>,
    paid: Vec<ClaimSlot>,
}

impl<'plan> Ledger<'plan> {
    pub fn new(plan: &'plan SettlementPlan) -> Self {
        Self {
            plan,
            balances: plan.accounts().iter().map(|a| a.opening_minor).collect(),
            settled: vec![None; plan.claims().len()],
            cursor: 0,
            changes: Vec::with_capacity(2 * plan.max_requests()),
            paid: Vec::with_capacity(plan.max_requests()),
        }
    }

    pub fn balance(&self, reader: InstanceId, id: AccountId) -> Option<i64> {
        let slot = self.plan.account_slot(id)?.0;
        if reader == self.plan.owner() || self.plan.accounts()[slot].reader == Some(reader) {
            Some(self.balances[slot])
        } else {
            None
        }
    }

    pub fn settled_at(&self, id: ClaimId) -> Option<LogicalInstant> {
        self.settled[self.plan.claim_slot(id)?.0]
    }

    pub fn outstanding(&self, id: ClaimId) -> Option<i64> {
        let slot = self.plan.claim_slot(id)?.0;
        if self.settled[slot].is_some() {
            return Some(0);
        }
        Some(self.plan.claims()[slot].amount_minor)
    }

    /// Requests are grouped by payer, then priority, then identical claim.
    /// No incoming credit is spendable until the next logical instant.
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
        for request in self.plan.requests()[self.cursor..]
            .iter()
            .take_while(|r| r.at == at)
        {
            let slot = request.claim;
            let claim = &self.plan.claims()[slot.0];
            if payer != Some(claim.payer) {
                payer = Some(claim.payer);
                remaining = self.balances[claim.payer.0];
            }
            let status = if self.settled[slot.0].is_some() {
                SettlementStatus::AlreadySettled
            } else if previous == Some(slot) {
                SettlementStatus::DuplicateRequest
            } else if remaining < claim.amount_minor {
                SettlementStatus::InsufficientFunds
            } else {
                if let Some(notice) = claim.notice
                    && notice.available <= at
                {
                    return Err(PostingError::InvalidNoticeTime {
                        claim: claim.id,
                        settlement: at,
                        available: notice.available,
                    });
                }
                remaining -= claim.amount_minor;
                self.changes.push((claim.payer, -claim.amount_minor));
                self.changes.push((claim.payee, claim.amount_minor));
                self.paid.push(slot);
                SettlementStatus::Paid
            };
            previous = Some(slot);
            outcomes.push(SettlementOutcome {
                delivery: request.delivery,
                occurrence: request.occurrence,
                claim: claim.id,
                status,
            });
        }
        self.reconcile()?;
        Ok(Postings {
            ledger: self,
            at,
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
            let total = i128::from(self.balances[slot.0]) + delta;
            let id = self.plan.accounts()[slot.0].id;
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
    at: LogicalInstant,
    count: usize,
}

impl Postings<'_, '_> {
    pub fn balance(&self, reader: InstanceId, id: AccountId) -> Option<i64> {
        self.ledger.balance(reader, id)
    }

    pub fn accounts_touched(&self) -> usize {
        self.ledger.changes.len()
    }

    pub fn paid(&self) -> &[ClaimSlot] {
        &self.ledger.paid
    }

    pub fn commit(self) {
        for &(slot, balance) in &self.ledger.changes {
            self.ledger.balances[slot.0] = balance;
        }
        for &slot in &self.ledger.paid {
            self.ledger.settled[slot.0] = Some(self.at);
        }
        self.ledger.cursor += self.count;
    }
}
