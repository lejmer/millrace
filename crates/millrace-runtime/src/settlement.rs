use millrace_accounting::{
    Ledger, LoanPosition, OpeningBalances, PostingError, Postings, SettlementOutcome,
};
use millrace_backend::Selection;
use millrace_core::{AccountId, ClaimId, InboxId, InstanceId};
use millrace_execution_ir::{DeliveryPlan, NoticeSlot};
use millrace_symbols::LogicalInstant;

use crate::{
    ActivationError, CommittedBatch, EventQueue, Simulation, StagedBatch,
    activation::StagedActivation, queue::visible,
};
mod draws;
use draws::Draws;
mod issued;
mod notices;
mod policy;
pub use notices::SettlementInbox;
use notices::{Due, Notices};

struct Conditional<'plan> {
    notices: Notices<'plan>,
    draws: Option<Box<Draws<'plan>>>,
}

pub struct SettlementRun<'plan> {
    pub(crate) ledger: Ledger<'plan>,
    pub(crate) external: EventQueue<'plan>,
    conditional: Conditional<'plan>,
    records: [Record<'plan>; 2],
    published: usize,
}

impl<'plan> SettlementRun<'plan> {
    pub fn new(opening: &OpeningBalances<'plan>) -> Self {
        let plan = opening.plan();
        Self {
            ledger: Ledger::new(opening),
            external: EventQueue::new(plan.schedule()),
            conditional: Conditional {
                notices: Notices::new(plan),
                draws: (!plan.advances().is_empty()).then(|| Box::new(Draws::new(plan))),
            },
            records: std::array::from_fn(|_| Record::buffer()),
            published: 0,
        }
    }

    pub(crate) fn fork(&self) -> Self {
        Self {
            ledger: self.ledger.fork(),
            external: self.external.clone(),
            conditional: Conditional {
                notices: self.conditional.notices.clone(),
                draws: self.conditional.draws.as_ref().map(|d| Box::new(d.fork())),
            },
            records: [self.records[self.published].clone(), Record::buffer()],
            published: 0,
        }
    }

    pub fn sequence(&self) -> u64 {
        self.records[self.published].sequence
    }
    pub fn latest(&self) -> Option<SettlementBatch<'_>> {
        (self.sequence() != 0).then_some(SettlementBatch {
            record: &self.records[self.published],
            conditional: &self.conditional,
            ledger: &self.ledger,
        })
    }
    #[inline]
    pub fn pending(&self) -> usize {
        self.external.pending()
            + self.conditional.notices.pending
            + self
                .conditional
                .draws
                .as_ref()
                .map_or(0, |d| d.pending.len())
    }
    #[inline]
    pub fn next_instant(&self) -> Option<LogicalInstant> {
        self.next_work().map(|(at, _)| at)
    }

    /// Keep the external membership decision with its time. A generated
    /// request cannot precede an earlier event since it always follows
    /// the last publication by exactly one logical batch.
    #[inline]
    fn next_work(&self) -> Option<(LogicalInstant, bool)> {
        let external = self.external.next_instant();
        if let Some(at) = self.conditional.draws.as_ref().and_then(|d| d.next()) {
            return Some((at, external == Some(at)));
        }
        match (external, self.conditional.notices.next_instant()) {
            (Some(at), Some(notice)) if notice < at => Some((notice, false)),
            (Some(at), _) => Some((at, true)),
            (None, notice) => notice.map(|at| (at, false)),
        }
    }

    /// Privileged pending requests. These are invisible to the lender
    /// until the next logical batch.
    pub fn pending_draws(&self) -> impl Iterator<Item = DeliveryPlan> + '_ {
        self.conditional.draws.iter().flat_map(|d| {
            d.pending
                .iter()
                .map(|s| d.plan.advances()[s.index()].request_delivery(d.plan))
        })
    }

    pub fn loan(&self, id: ClaimId) -> Option<LoanPosition> {
        self.ledger.loan(id)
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
        let Some((at, scheduled)) = self
            .next_work()
            .filter(|(at, _)| at.second <= through_second)
        else {
            return Ok(None);
        };
        let sequence = self.sequence() + 1;
        let staged = &mut self.records[self.published ^ 1];
        let postings = if let Some(draws) = &mut self.conditional.draws {
            let plan = draws.plan;
            draws.stage(at, |rule| {
                policy::permits(
                    rule,
                    plan,
                    &self.conditional.notices,
                    self.ledger.balances(),
                    at,
                )
            });
            self.ledger.stage_with_draws(at, &draws.pending)?
        } else if scheduled {
            self.ledger.stage(at)?
        } else {
            self.ledger.stage_idle(at)
        };
        let external = if scheduled {
            Some(self.external.stage_at(at))
        } else {
            None
        };
        staged.external = external.as_ref().map_or(&[], StagedBatch::due);
        staged.instant = at;
        staged.accounts_touched = postings.accounts_touched();
        staged.sequence = sequence;
        let (due, next) = self.conditional.notices.stage(at);
        staged.due = due;
        Ok(Some(SettlementAttempt {
            next,
            postings,
            external,
            conditional: &mut self.conditional,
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

#[derive(Clone)]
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
    conditional: &'a Conditional<'a>,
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

    /// Privileged creations in payment order. Publication does not imply
    /// that the recipient can see these messages yet.
    pub fn issued_notices(&self) -> impl Iterator<Item = DeliveryPlan> + '_ {
        self.outcomes()
            .zip(self.ledger.committed_requests())
            .filter(|(outcome, _)| outcome.status == millrace_accounting::SettlementStatus::Paid)
            .filter_map(|(_, request)| self.issued_notice(request))
    }

    pub(crate) fn issued_notice(
        &self,
        paid: &millrace_execution_ir::RequestPlan,
    ) -> Option<DeliveryPlan> {
        let notices = &self.conditional.notices;
        Some(notices.message(notices.route(paid)?, self.instant()))
    }

    /// Privileged view of all issued notices delivered in this batch.
    pub fn delivered_notices(&self) -> SettlementInbox<'a> {
        self.conditional
            .notices
            .delivered(self.ledger, self.record.due)
    }

    /// Approved and refused requests. A refusal leaves zero principal.
    pub fn draws(&self) -> impl Iterator<Item = (DeliveryPlan, LoanPosition)> + '_ {
        self.conditional.draws.iter().flat_map(|d| {
            d.latest.iter().map(|&s| {
                (
                    d.plan.advances()[s.index()].request_delivery(d.plan),
                    self.ledger.loan_at_slot(s).expect("committed draw"),
                )
            })
        })
    }

    /// Privileged requests created at this commit.
    pub fn issued_draws(&self) -> impl Iterator<Item = DeliveryPlan> + '_ {
        self.conditional.draws.iter().flat_map(|d| {
            d.pending
                .iter()
                .map(|s| d.plan.advances()[s.index()].request_delivery(d.plan))
        })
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
        self.read_inbox(recipient, inbox, false)
    }

    #[inline(always)]
    fn read_inbox(
        &self,
        recipient: InstanceId,
        inbox: InboxId,
        staged: bool,
    ) -> SettlementInbox<'a> {
        // All three sources have disjoint ports. Serve an external hit
        // without searching any pending or published draw slots.
        let messages = visible(self.record.external, recipient, inbox);
        if !messages.is_empty() {
            return SettlementInbox::external(messages);
        }
        if let Some(d) = &self.conditional.draws {
            let slots = if staged { &d.pending } else { &d.latest };
            if !slots.is_empty()
                && let Some(view) = d.inbox(slots, recipient, inbox)
            {
                return view;
            }
        }
        if self.record.due.count == 0 {
            return SettlementInbox::external(messages);
        }
        self.conditional
            .notices
            .inbox(self.ledger, self.record.due, recipient, inbox)
    }
}

#[must_use]
pub struct SettlementAttempt<'run, 'plan> {
    next: Option<NoticeSlot>,
    postings: Postings<'run, 'plan>,
    external: Option<StagedBatch<'run, 'plan>>,
    conditional: &'run mut Conditional<'plan>,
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
            conditional: self.conditional,
        }
        .read_inbox(recipient, inbox, true)
    }

    /// Model checks see only the admitted external use at this instant.
    #[inline]
    pub(crate) fn trigger(&self, check: &millrace_execution_ir::CheckPlan) -> Option<i64> {
        let mail = self
            .external
            .as_ref()?
            .inbox(check.reader, check.inbox)
            .first()?;
        let millrace_symbols::EventPayload::Money { minor_units, .. } = mail.payload else {
            unreachable!("validated check inbox")
        };
        Some(minor_units)
    }

    pub(crate) fn pre_balances(&self) -> &[i64] {
        self.postings.ledger().balances()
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
        self.conditional
            .notices
            .commit(self.staged.due, self.next, self.postings.paid());
        let ledger = self.postings.commit();
        if let Some(batch) = self.external {
            batch.commit();
        }
        if let Some(draws) = &mut self.conditional.draws {
            draws.commit();
        }
        *self.published ^= 1;
        SettlementBatch {
            conditional: self.conditional,
            record: self.staged,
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
