use millrace_accounting::{Ledger, OpeningBalances, PostingError, Postings, SettlementOutcome};
use millrace_core::{AccountId, ClaimId, InboxId, InstanceId};
use millrace_execution_ir::{DeliveryPlan, SettlementPlan};
use millrace_symbols::{EventPayload, LogicalInstant};
use std::{
    cmp::{Ordering, Reverse},
    collections::BinaryHeap,
};

use crate::{EventQueue, StagedBatch, queue::visible};

/// Reserved notice IDs are unique. Heap order matches the calendar's
/// collecting inbox order, including for several notices due together.
#[derive(Clone, Copy, Debug)]
struct Notice(DeliveryPlan);

impl Ord for Notice {
    fn cmp(&self, other: &Self) -> Ordering {
        let key = |d: DeliveryPlan| (d.available, d.recipient, d.inbox, d.id);
        key(self.0).cmp(&key(other.0))
    }
}
impl PartialOrd for Notice {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Notice {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Notice {}

type Pending = BinaryHeap<Reverse<Notice>>;

pub struct SettlementRun<'plan> {
    plan: &'plan SettlementPlan,
    ledger: Ledger<'plan>,
    external: EventQueue<'plan>,
    pending: Pending,
    latest: SettlementBatch<'plan>,
    scratch: SettlementBatch<'plan>,
}

impl<'plan> SettlementRun<'plan> {
    pub fn new(opening: &OpeningBalances<'plan>) -> Self {
        let plan = opening.plan();
        Self {
            plan,
            ledger: Ledger::new(opening),
            external: EventQueue::new(plan.schedule()),
            pending: BinaryHeap::with_capacity(plan.notice_capacity()),
            latest: SettlementBatch::buffer(plan),
            scratch: SettlementBatch::buffer(plan),
        }
    }

    pub fn sequence(&self) -> u64 {
        self.latest.sequence
    }
    pub fn latest(&self) -> Option<&SettlementBatch<'plan>> {
        (self.sequence() != 0).then_some(&self.latest)
    }
    pub fn pending(&self) -> usize {
        self.external.pending() + self.pending.len()
    }
    pub fn next_instant(&self) -> Option<LogicalInstant> {
        let external = self.external.next_instant();
        let notice = self.pending.peek().map(|Reverse(Notice(d))| d.available);
        external.into_iter().chain(notice).min()
    }

    /// The ledger and its declared account readers see committed cash only.
    pub fn balance(&self, reader: InstanceId, id: AccountId) -> Option<i64> {
        self.ledger.balance(reader, id)
    }
    /// Privileged ledger inspection in minor units.
    pub fn outstanding(&self, id: ClaimId) -> Option<i64> {
        self.ledger.outstanding(id)
    }
    pub fn settled_at(&self, id: ClaimId) -> Option<LogicalInstant> {
        self.ledger.settled_at(id)
    }

    /// Combine scheduled work and actually issued notices at one instant.
    /// No cursor, ledger row or publication changes on an error or abort.
    pub fn stage_next(
        &mut self,
        through_second: u64,
    ) -> Result<Option<SettlementAttempt<'_, 'plan>>, PostingError> {
        let Some(at) = self.next_instant().filter(|at| at.second <= through_second) else {
            return Ok(None);
        };
        let staged = &mut self.scratch;
        let postings = self.ledger.stage(at, &mut staged.outcomes)?;
        let external = if self.external.next_instant() == Some(at) {
            self.external.stage_next(through_second)
        } else {
            None
        };
        staged.external = external.as_ref().map_or(&[], StagedBatch::due);
        staged.instant = at;
        staged.accounts_touched = postings.accounts_touched();
        staged.sequence = self.latest.sequence + 1;
        staged.notices.clear();
        // Read a sorted prefix without consuming it. Restore the heap before
        // lending the view, so even a forgotten attempt cannot lose mail.
        while self
            .pending
            .peek()
            .is_some_and(|Reverse(Notice(d))| d.available == at)
        {
            let Reverse(Notice(d)) = self.pending.pop().expect("peeked notice");
            staged.notices.push(d);
        }
        for &d in &staged.notices {
            self.pending.push(Reverse(Notice(d)));
        }
        Ok(Some(SettlementAttempt {
            plan: self.plan,
            postings,
            external,
            pending: &mut self.pending,
            staged,
            latest: &mut self.latest,
        }))
    }
}

pub struct SettlementBatch<'plan> {
    sequence: u64,
    instant: LogicalInstant,
    external: &'plan [DeliveryPlan],
    notices: Vec<DeliveryPlan>,
    outcomes: Vec<SettlementOutcome>,
    accounts_touched: usize,
}

impl SettlementBatch<'_> {
    fn buffer(plan: &SettlementPlan) -> Self {
        Self {
            sequence: 0,
            accounts_touched: 0,
            instant: LogicalInstant {
                second: 0,
                batch: 0,
            },
            external: &[],
            notices: Vec::with_capacity(plan.notice_capacity()),
            outcomes: Vec::with_capacity(plan.max_requests()),
        }
    }
    pub fn sequence(&self) -> u64 {
        self.sequence
    }
    pub fn instant(&self) -> LogicalInstant {
        self.instant
    }
    /// Number of distinct balance rows in the committed write set.
    pub fn accounts_touched(&self) -> usize {
        self.accounts_touched
    }
    /// Privileged trace of requests and their disposition.
    pub fn outcomes(&self) -> &[SettlementOutcome] {
        &self.outcomes
    }
    pub fn inbox(&self, recipient: InstanceId, inbox: InboxId) -> &[DeliveryPlan] {
        // Notice ports cannot also receive external messages.
        let messages = visible(self.external, recipient, inbox);
        if messages.is_empty() {
            return visible(&self.notices, recipient, inbox);
        }
        messages
    }
}

#[must_use]
pub struct SettlementAttempt<'run, 'plan> {
    plan: &'plan SettlementPlan,
    postings: Postings<'run, 'plan>,
    external: Option<StagedBatch<'run, 'plan>>,
    pending: &'run mut Pending,
    staged: &'run mut SettlementBatch<'plan>,
    latest: &'run mut SettlementBatch<'plan>,
}

impl<'run, 'plan> SettlementAttempt<'run, 'plan> {
    pub fn instant(&self) -> LogicalInstant {
        self.staged.instant
    }
    pub fn balance(&self, reader: InstanceId, id: AccountId) -> Option<i64> {
        self.postings.balance(reader, id)
    }
    pub fn inbox(&self, recipient: InstanceId, inbox: InboxId) -> &[DeliveryPlan] {
        self.staged.inbox(recipient, inbox)
    }

    /// No callbacks or fallible arithmetic. Each claim can add at most
    /// one notice to the preallocated heap over the lifetime of the run.
    pub fn commit(self) -> &'run SettlementBatch<'plan> {
        for _ in &self.staged.notices {
            self.pending.pop();
        }
        for request in self.postings.paid() {
            let claim = &self.plan.claims()[request.claim.index()];
            if let Some(slot) = claim.notice {
                let n = &self.plan.tables().notices[slot.index()];
                self.pending.push(Reverse(Notice(DeliveryPlan {
                    id: n.delivery,
                    occurrence: n.occurrence,
                    source: self.plan.owner(),
                    occurred: self.staged.instant,
                    payload: EventPayload::Claim(claim.id),
                    recipient: n.recipient,
                    inbox: n.inbox,
                    available: n.available,
                    rank: None,
                })));
            }
        }
        self.postings.commit();
        if let Some(batch) = self.external {
            batch.commit();
        }
        std::mem::swap(self.latest, self.staged);
        self.latest
    }
}
