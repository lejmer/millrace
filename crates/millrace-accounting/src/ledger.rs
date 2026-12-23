use millrace_core::{AccountId, ClaimId, DeliveryId, InstanceId, OccurrenceId};
use millrace_execution_ir::{ClaimSlot, DeliverySlot, RequestPlan, SettlementPlan};
use millrace_symbols::{EventPayload, LogicalInstant};
use std::{error::Error, fmt};

use crate::{OpeningBalances, postings::WriteSet};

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
    changes: WriteSet,
    // Both buffers follow the plan's request order. Keep the latest
    // decisions readable until the next successful commit.
    decisions: [Vec<SettlementStatus>; 2],
    published: usize,
    paid_count: usize,
}

impl<'plan> Ledger<'plan> {
    pub fn new(opening: &OpeningBalances<'plan>) -> Self {
        let plan = opening.plan();
        Self {
            plan,
            balances: opening.balances().to_vec(),
            settled: vec![None; plan.claims().len()],
            cursor: 0,
            changes: WriteSet::new(plan),
            decisions: std::array::from_fn(|_| Vec::with_capacity(plan.max_requests())),
            published: 0,
            paid_count: 0,
        }
    }

    /// Privileged, end-of-batch state for checkpoint verification.
    pub fn balances(&self) -> &[i64] {
        &self.balances
    }

    pub fn successful_deliveries(&self) -> impl Iterator<Item = Option<DeliveryId>> + '_ {
        let calendar = self.plan.schedule().deliveries();
        self.settled
            .iter()
            .map(|slot| slot.map(|s| calendar[s.index()].id))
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

    /// Logical requests behind the latest decisions in posting order.
    pub fn committed_requests(&self) -> &[RequestPlan] {
        let count = self.decisions[self.published].len();
        &self.plan.requests()[self.cursor - count..self.cursor]
    }

    /// Reconstruct the latest privileged trace from the committed request
    /// range and one status per use. The calendar retains both identities.
    #[inline]
    pub fn outcomes(
        &self,
    ) -> impl ExactSizeIterator<Item = SettlementOutcome> + DoubleEndedIterator + '_ {
        let statuses = &self.decisions[self.published];
        let requests = self.committed_requests();
        requests.iter().zip(statuses).map(|(r, &status)| {
            let delivery = &self.plan.schedule().deliveries()[r.delivery.index()];
            let EventPayload::Claim(claim) = delivery.payload else {
                unreachable!("validated request payload");
            };
            SettlementOutcome {
                delivery: delivery.id,
                occurrence: delivery.occurrence,
                claim,
                status,
            }
        })
    }

    /// Invalidate provisional entries without replacing the committed trace.
    /// The grouped write set checks membership against its active prefix.
    #[inline]
    pub fn reset_staging(&mut self) {
        self.changes.clear();
        self.paid_count = 0;
        self.decisions[self.published ^ 1].clear();
    }

    /// Requests are grouped by payer, then priority, then identical claim.
    /// No incoming credit is spendable until the next logical instant.
    #[inline]
    pub fn stage(&mut self, at: LogicalInstant) -> Result<Postings<'_, 'plan>, PostingError> {
        self.reset_staging();
        let outcomes = &mut self.decisions[self.published ^ 1];
        let mut payer = None;
        let mut previous = None;
        let mut remaining = 0;
        for request in self.plan.requests_at(self.cursor, at) {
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
                self.changes
                    .transfer(claim.payer, claim.payee, claim.amount_minor);
                self.paid_count += 1;
                SettlementStatus::Paid
            };
            previous = Some(slot);
            outcomes.push(status);
        }
        if self.paid_count != 0 {
            self.changes
                .reconcile(self.plan.accounts(), &self.balances)?;
        }
        Ok(Postings { ledger: self })
    }
}

/// A checked write set. Only the scheduler decides whether to publish it.
#[must_use]
pub struct Postings<'run, 'plan> {
    ledger: &'run mut Ledger<'plan>,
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

    #[inline]
    pub fn paid(&self) -> impl Iterator<Item = &RequestPlan> {
        let ledger = &self.ledger;
        let statuses = &ledger.decisions[ledger.published ^ 1];
        ledger.plan.requests()[ledger.cursor..]
            .iter()
            .zip(statuses)
            .filter_map(|(request, &status)| (status == SettlementStatus::Paid).then_some(request))
            .take(ledger.paid_count)
    }

    #[inline]
    pub fn commit(self) -> &'run Ledger<'plan> {
        let ledger = self.ledger;
        ledger.changes.publish(&mut ledger.balances);
        ledger.published ^= 1;
        let statuses = &ledger.decisions[ledger.published];
        if ledger.paid_count != 0 {
            for (request, &status) in ledger.plan.requests()[ledger.cursor..].iter().zip(statuses) {
                if status == SettlementStatus::Paid {
                    ledger.settled[request.claim.index()] = Some(request.delivery);
                }
            }
        }
        ledger.cursor += statuses.len();
        ledger
    }
}
