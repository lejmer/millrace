use millrace_accounting::{Ledger, OpeningBalances, PostingError, Postings, SettlementOutcome};
use millrace_backend::Selection;
use millrace_core::{AccountId, ClaimId, InboxId, InstanceId};
use millrace_execution_ir::{DeliveryPlan, NoticeSlot};
use millrace_symbols::LogicalInstant;

use crate::{
    ActivationError, CommittedBatch, EventQueue, Simulation, StagedBatch,
    activation::StagedActivation, queue::visible,
};
mod issued;
mod notices;
pub use notices::SettlementInbox;
use notices::{Due, Notices};

pub struct SettlementRun<'plan> {
    pub(crate) ledger: Ledger<'plan>,
    pub(crate) external: EventQueue<'plan>,
    notices: Notices<'plan>,
    records: [Record<'plan>; 2],
    published: usize,
}

impl<'plan> SettlementRun<'plan> {
    pub fn new(opening: &OpeningBalances<'plan>) -> Self {
        let plan = opening.plan();
        Self {
            ledger: Ledger::new(opening),
            external: EventQueue::new(plan.schedule()),
            notices: Notices::new(plan),
            records: std::array::from_fn(|_| Record::buffer()),
            published: 0,
        }
    }

    pub fn sequence(&self) -> u64 {
        self.records[self.published].sequence
    }
    pub fn latest(&self) -> Option<SettlementBatch<'_>> {
        (self.sequence() != 0).then_some(SettlementBatch {
            record: &self.records[self.published],
            notices: &self.notices,
            ledger: &self.ledger,
        })
    }
    pub fn pending(&self) -> usize {
        self.external.pending() + self.notices.pending
    }
    #[inline]
    pub fn next_instant(&self) -> Option<LogicalInstant> {
        let external = self.external.next_instant();
        match self.notices.next_instant() {
            None => external,
            Some(notice) => Some(external.map_or(notice, |at| at.min(notice))),
        }
    }

    /// Bind an authorised client to one reader without lending the trace.
    pub fn recipient(&self, reader: InstanceId) -> RecipientView<'_> {
        RecipientView { run: self, reader }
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
    #[inline(always)]
    pub fn stage_next(
        &mut self,
        through_second: u64,
    ) -> Result<Option<SettlementAttempt<'_, 'plan>>, PostingError> {
        let Some(at) = self.next_instant().filter(|at| at.second <= through_second) else {
            return Ok(None);
        };
        let sequence = self.sequence() + 1;
        let staged = &mut self.records[self.published ^ 1];
        let postings = self.ledger.stage(at)?;
        let external = if self.external.next_instant() == Some(at) {
            Some(self.external.stage_at(at))
        } else {
            None
        };
        staged.external = external.as_ref().map_or(&[], StagedBatch::due);
        staged.instant = at;
        staged.accounts_touched = postings.accounts_touched();
        staged.sequence = sequence;
        let (due, next) = if self.notices.pending == 0 {
            (Due::default(), None)
        } else {
            self.notices.stage(at)
        };
        staged.due = due;
        Ok(Some(SettlementAttempt {
            next,
            postings,
            external,
            notices: &mut self.notices,
            staged,
            published: &mut self.published,
        }))
    }
}

/// Read-only latest publication without privileged request, queue or
/// claim access. The host authenticates the reader before lending this view.
pub struct RecipientView<'a> {
    run: &'a SettlementRun<'a>,
    reader: InstanceId,
}

impl<'a> RecipientView<'a> {
    pub fn balance(&self, account: AccountId) -> Option<i64> {
        self.run.balance(self.reader, account)
    }

    pub fn inbox(&self, inbox: InboxId) -> SettlementInbox<'a> {
        match self.run.latest() {
            Some(batch) => batch.inbox(self.reader, inbox),
            None => SettlementInbox::external(&[]),
        }
    }
}

struct Record<'plan> {
    sequence: u64,
    instant: LogicalInstant,
    external: &'plan [DeliveryPlan],
    due: Due,
    accounts_touched: usize,
}

impl Record<'_> {
    fn buffer() -> Self {
        Self {
            sequence: 0,
            accounts_touched: 0,
            instant: LogicalInstant {
                second: 0,
                batch: 0,
            },
            external: &[],
            due: Due::default(),
        }
    }
}

/// Borrowed committed state. No delivery buffer is retained per batch.
pub struct SettlementBatch<'a> {
    record: &'a Record<'a>,
    pub(crate) ledger: &'a Ledger<'a>,
    notices: &'a Notices<'a>,
}

impl<'a> SettlementBatch<'a> {
    pub fn sequence(&self) -> u64 {
        self.record.sequence
    }
    pub fn instant(&self) -> LogicalInstant {
        self.record.instant
    }
    /// Number of distinct balance rows in the committed write set.
    pub fn accounts_touched(&self) -> usize {
        self.record.accounts_touched
    }
    /// All external contenders, including those hidden by rank.
    pub fn external_deliveries(&self) -> &'a [DeliveryPlan] {
        self.record.external
    }

    /// Privileged view of all issued notices delivered in this batch.
    pub fn delivered_notices(&self) -> SettlementInbox<'a> {
        self.notices.delivered(self.ledger, self.record.due)
    }

    /// Privileged trace of requests and their disposition.
    #[inline]
    pub fn outcomes(
        &self,
    ) -> impl ExactSizeIterator<Item = SettlementOutcome> + DoubleEndedIterator + 'a {
        self.ledger.outcomes()
    }
    #[inline]
    pub fn inbox(&self, recipient: InstanceId, inbox: InboxId) -> SettlementInbox<'a> {
        // Notice ports cannot also receive external messages.
        let messages = visible(self.record.external, recipient, inbox);
        if !messages.is_empty() || self.record.due.count == 0 {
            return SettlementInbox::external(messages);
        }
        self.notices
            .inbox(self.ledger, self.record.due, recipient, inbox)
    }
}

#[must_use]
pub struct SettlementAttempt<'run, 'plan> {
    next: Option<NoticeSlot>,
    postings: Postings<'run, 'plan>,
    external: Option<StagedBatch<'run, 'plan>>,
    notices: &'run mut Notices<'plan>,
    staged: &'run mut Record<'plan>,
    published: &'run mut usize,
}

impl<'run, 'plan> SettlementAttempt<'run, 'plan> {
    pub fn instant(&self) -> LogicalInstant {
        self.staged.instant
    }
    pub fn balance(&self, reader: InstanceId, id: AccountId) -> Option<i64> {
        self.postings.balance(reader, id)
    }
    #[inline]
    pub fn inbox(&self, recipient: InstanceId, inbox: InboxId) -> SettlementInbox<'_> {
        SettlementBatch {
            record: self.staged,
            ledger: self.postings.ledger(),
            notices: self.notices,
        }
        .inbox(recipient, inbox)
    }

    /// Evaluate a bound numerical check before either publication. The host
    /// fills its inputs from authorised reads of this attempt's pre-state.
    #[inline]
    pub fn stage_check<'check, 'rows>(
        self,
        run: &'check mut Simulation<'_>,
        selection: Selection<'rows>,
    ) -> Result<CheckedSettlement<'run, 'plan, 'check, 'rows>, ActivationError> {
        let check = run.stage(selection)?;
        Ok(CheckedSettlement {
            settlement: self,
            check,
        })
    }

    /// Each claim activates at most once. All checks precede publication.
    #[inline(always)]
    pub fn commit(self) -> SettlementBatch<'run> {
        self.notices
            .commit(self.staged.due, self.next, self.postings.paid());
        let ledger = self.postings.commit();
        if let Some(batch) = self.external {
            batch.commit();
        }
        *self.published ^= 1;
        SettlementBatch {
            record: self.staged,
            notices: self.notices,
            ledger,
        }
    }
}

/// A single publication boundary for one settlement and its numerical
/// check. Neither half can be committed separately through this handle.
#[must_use]
pub struct CheckedSettlement<'run, 'plan, 'check, 'rows> {
    settlement: SettlementAttempt<'run, 'plan>,
    check: StagedActivation<'check, 'rows>,
}

impl<'run, 'check> CheckedSettlement<'run, '_, 'check, '_> {
    /// Both attempts have succeeded. No callbacks or fallible work remain.
    #[inline]
    pub fn commit(self) -> (SettlementBatch<'run>, &'check CommittedBatch) {
        let result = self.check.commit();
        (self.settlement.commit(), result)
    }
}
