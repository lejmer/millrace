use super::Notices;
use millrace_core::{InboxId, InstanceId};
use millrace_execution_ir::{AdvanceSlot, SettlementPlan};
use millrace_symbols::LogicalInstant;

use super::SettlementInbox;

/// Next-batch responses cannot straddle two future instants. Rotate
/// three bounded lists to preserve both the last publication and retries.
pub(super) struct Draws<'a> {
    pub plan: &'a SettlementPlan,
    cursor: usize,
    staged_cursor: usize,
    staged: Vec<AdvanceSlot>,
    pub pending: Vec<AdvanceSlot>,
    pub latest: Vec<AdvanceSlot>,
}

impl<'a> Draws<'a> {
    pub fn new(plan: &'a SettlementPlan) -> Self {
        let buffer = || Vec::with_capacity(plan.max_advances());
        Self {
            plan,
            cursor: 0,
            staged_cursor: 0,
            staged: buffer(),
            pending: buffer(),
            latest: buffer(),
        }
    }

    #[inline]
    pub fn next(&self) -> Option<LogicalInstant> {
        let rule = &self.plan.advances()[self.pending.first()?.index()];
        Some(rule.request_delivery(self.plan).available)
    }

    #[inline]
    pub fn stage(&mut self, notices: &Notices<'_>, at: LogicalInstant) {
        debug_assert!(self.next().is_none_or(|due| due == at));
        self.staged.clear();
        self.staged_cursor = self.cursor;
        for rule in &self.plan.advances()[self.cursor..] {
            let offer = &self.plan.schedule().deliveries()[rule.offer.index()];
            if offer.available != at {
                break;
            }
            // Reconstruct the policy's observation, including notices due
            // in this batch. Neither a settled but undisclosed payment nor
            // an unissued route is an observation.
            let claim = &self.plan.claims()[rule.unless_notified.index()];
            if !notices.disclosed(claim.notice.expect("checked guard"), at) {
                self.staged
                    .push(AdvanceSlot::new(self.staged_cursor).expect("checked offer count"));
            }
            self.staged_cursor += 1;
        }
    }

    #[inline]
    pub fn commit(&mut self) {
        self.cursor = self.staged_cursor;
        if self.pending.is_empty() && self.staged.is_empty() {
            self.latest.clear();
            return;
        }
        std::mem::swap(&mut self.latest, &mut self.pending);
        std::mem::swap(&mut self.pending, &mut self.staged);
    }

    pub fn inbox<'r>(
        &'r self,
        slots: &'r [AdvanceSlot],
        recipient: InstanceId,
        inbox: InboxId,
    ) -> Option<SettlementInbox<'r>> {
        let address = |s: &AdvanceSlot| {
            let rule = &self.plan.advances()[s.index()];
            (
                self.plan.schedule().deliveries()[rule.offer.index()].source,
                rule.inbox,
            )
        };
        let key = (recipient, inbox);
        let start = slots.partition_point(|s| address(s) < key);
        let end = slots.partition_point(|s| address(s) <= key);
        (start < end).then(|| SettlementInbox::draws(self.plan, &slots[start..end]))
    }
}
