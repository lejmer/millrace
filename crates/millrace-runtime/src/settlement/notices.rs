use millrace_accounting::Ledger;
use millrace_core::{InboxId, InstanceId};
use millrace_execution_ir::{
    AdvanceSlot, DeliveryPlan, NoticePlan, NoticeSlot, RequestPlan, SettlementPlan,
};
use millrace_symbols::{EventPayload, LogicalInstant};

use super::issued::Issued;

/// Slots are in delivery order. Issued bits remain readable after commit.
/// The minimum and count distinguish pending work from earlier deliveries.
#[derive(Clone)]
pub(super) struct Notices<'plan> {
    plan: &'plan SettlementPlan,
    issued: Issued,
    first: Option<NoticeSlot>,
    pub(super) pending: usize,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Due {
    start: usize,
    end: usize,
    pub(super) count: usize,
}

impl<'plan> Notices<'plan> {
    pub(super) fn new(plan: &'plan SettlementPlan) -> Self {
        Self {
            plan,
            issued: Issued::new(plan.notice_capacity()),
            first: None,
            pending: 0,
        }
    }

    #[inline]
    pub(super) fn next_instant(&self) -> Option<LogicalInstant> {
        Some(self.plan.tables().notices[self.first?.index()].available())
    }

    /// Validation guarantees that the rule's policy is this route's recipient.
    pub(super) fn disclosed(&self, slot: NoticeSlot, at: LogicalInstant) -> bool {
        self.plan.tables().notices[slot.index()].available() <= at
            && self.issued.contains(slot.index())
    }

    /// Borrow the prefix without changing the index. The end must stop just
    /// after the last due slot, since this commit can issue earlier than
    /// the old successor (but strictly after this instant).
    #[inline]
    pub(super) fn stage(&self, at: LogicalInstant) -> (Due, Option<NoticeSlot>) {
        let Some(first) = self.first else {
            return (Due::default(), None);
        };
        let start = first.index();
        if self.plan.tables().notices[start].available() != at {
            return (Due::default(), Some(first));
        }
        let due = Due {
            start,
            end: start + 1,
            count: 1,
        };
        if self.pending == 1 {
            return (due, None);
        }
        self.extend_due(due, at)
    }

    fn extend_due(&self, mut due: Due, at: LogicalInstant) -> (Due, Option<NoticeSlot>) {
        let routes = &self.plan.tables().notices;
        // A full pending suffix with its last route due now has no
        // holes or later instants. Leave reconstruction to the reader.
        if self.pending == routes.len() - due.start {
            if routes[due.end].available() != at {
                return (due, NoticeSlot::new(due.end));
            }
            if routes[routes.len() - 1].available() == at {
                due.end = routes.len();
                due.count = self.pending;
                return (due, None);
            }
        }
        while due.count < self.pending {
            let index = self.issued.next_from(due.end).expect("pending successor");
            if routes[index].available() != at {
                return (due, NoticeSlot::new(index));
            }
            due.end = index + 1;
            due.count += 1;
        }
        (due, None)
    }

    #[inline]
    pub(super) fn commit<'a>(
        &mut self,
        due: Due,
        next: Option<NoticeSlot>,
        paid: impl Iterator<Item = &'a RequestPlan>,
    ) {
        if due.count != 0 {
            self.pending -= due.count;
            self.first = next;
        }
        if self.plan.notice_capacity() == 0 {
            return;
        }
        for payment in paid {
            if let Some(slot) = self.plan.claims()[payment.claim.index()].notice {
                self.issued.insert(slot.index());
                self.first = Some(self.first.map_or(slot, |old| old.min(slot)));
                self.pending += 1;
            }
        }
    }

    /// Issuance and delivery refer to the same reserved occurrence and use.
    #[inline]
    pub(super) fn message(&self, route: &NoticePlan, occurred: LogicalInstant) -> DeliveryPlan {
        DeliveryPlan {
            id: route.delivery,
            occurrence: route.occurrence,
            source: self.plan.owner(),
            occurred,
            payload: EventPayload::Claim(self.plan.claims()[route.claim.index()].id),
            recipient: route.recipient,
            inbox: route.inbox,
            available: route.available(),
            rank: None,
        }
    }

    pub(super) fn route(&self, request: &RequestPlan) -> Option<&NoticePlan> {
        let slot = self.plan.claims()[request.claim.index()].notice?;
        Some(&self.plan.tables().notices[slot.index()])
    }

    #[inline]
    pub(super) fn delivered<'a>(
        &'a self,
        ledger: &'a Ledger<'plan>,
        due: Due,
    ) -> SettlementInbox<'a> {
        SettlementInbox::conditional(self, ledger, due.start, due.end, due.count)
    }

    #[inline]
    pub(super) fn inbox<'a>(
        &'a self,
        ledger: &'a Ledger<'plan>,
        due: Due,
        recipient: InstanceId,
        inbox: InboxId,
    ) -> SettlementInbox<'a> {
        if due.count == 1 {
            let route = &self.plan.tables().notices[due.start];
            if (route.recipient, route.inbox) == (recipient, inbox) {
                return self.delivered(ledger, due);
            }
            return SettlementInbox::external(&[]);
        }
        self.inbox_range(ledger, due, recipient, inbox)
    }

    fn inbox_range<'a>(
        &'a self,
        ledger: &'a Ledger<'plan>,
        due: Due,
        recipient: InstanceId,
        inbox: InboxId,
    ) -> SettlementInbox<'a> {
        let routes = &self.plan.tables().notices[due.start..due.end];
        let key = (recipient, inbox);
        let address = |n: &NoticePlan| (n.recipient, n.inbox);
        // One destination is common even for a very wide burst.
        let first = address(&routes[0]);
        let last = address(&routes[routes.len() - 1]);
        if key < first || key > last {
            return SettlementInbox::external(&[]);
        }
        let start = if key == first {
            due.start
        } else {
            due.start + routes.partition_point(|n| address(n) < key)
        };
        let end = if key == last {
            due.end
        } else {
            due.start + routes.partition_point(|n| address(n) <= key)
        };
        // All declarations between the endpoints share the instant, but
        // some of the claims may never have paid.
        let remaining = if start == due.start && end == due.end {
            due.count
        } else {
            let mut cursor = start;
            let mut count = 0;
            while cursor < end
                && let Some(i) = self.issued.next_from(cursor).filter(|&i| i < end)
            {
                cursor = i + 1;
                count += 1;
            }
            count
        };
        SettlementInbox::conditional(self, ledger, start, end, remaining)
    }
}

/// A recipient-scoped view. Only requested deliveries are materialised.
/// The underlying calendar and settlement records stay borrowed.
pub struct SettlementInbox<'a> {
    source: Source<'a>,
    remaining: usize,
}

enum Source<'a> {
    External(std::slice::Iter<'a, DeliveryPlan>),
    Draws(&'a SettlementPlan, std::slice::Iter<'a, AdvanceSlot>),
    Conditional {
        notices: &'a Notices<'a>,
        ledger: &'a Ledger<'a>,
        cursor: usize,
        dense: bool,
    },
}

impl<'a> SettlementInbox<'a> {
    #[inline]
    pub(super) fn external(messages: &'a [DeliveryPlan]) -> Self {
        Self {
            source: Source::External(messages.iter()),
            remaining: messages.len(),
        }
    }

    pub(super) fn draws(plan: &'a SettlementPlan, slots: &'a [AdvanceSlot]) -> Self {
        Self {
            source: Source::Draws(plan, slots.iter()),
            remaining: slots.len(),
        }
    }

    #[inline]
    fn conditional(
        notices: &'a Notices<'a>,
        ledger: &'a Ledger<'a>,
        start: usize,
        end: usize,
        remaining: usize,
    ) -> Self {
        Self {
            source: Source::Conditional {
                notices,
                ledger,
                cursor: start,
                // Staging or recipient filtering already counted issued slots.
                // A full range can be read directly, including a single notice.
                dense: remaining == end - start,
            },
            remaining,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.remaining == 0
    }
}

impl Iterator for SettlementInbox<'_> {
    type Item = DeliveryPlan;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        self.remaining -= 1;
        match &mut self.source {
            Source::External(iter) => iter.next().copied(),
            Source::Draws(plan, slots) => {
                Some(plan.advances()[slots.next()?.index()].request_delivery(plan))
            }
            Source::Conditional {
                notices,
                ledger,
                cursor,
                dense,
            } => {
                let index = if *dense {
                    *cursor
                } else {
                    notices.issued.next_from(*cursor).expect("counted notice")
                };
                *cursor = index + 1;
                let route = &notices.plan.tables().notices[index];
                let occurred = ledger
                    .settled_at_slot(route.claim)
                    .expect("issued by a committed payment");
                Some(notices.message(route, occurred))
            }
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl ExactSizeIterator for SettlementInbox<'_> {}
