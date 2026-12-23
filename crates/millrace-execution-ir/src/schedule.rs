use millrace_core::{DeliveryId, InboxId, InstanceId, OccurrenceId};
use millrace_symbols::{EventPayload, LogicalInstant};

/// An authorised use of an external occurrence. The delivery ID refers
/// back to the authored timing rule, including any explicit rank.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeliveryPlan {
    pub id: DeliveryId,
    pub occurrence: OccurrenceId,
    pub source: InstanceId,
    pub occurred: LogicalInstant,
    pub payload: EventPayload,
    pub recipient: InstanceId,
    pub inbox: InboxId,
    pub available: LogicalInstant,
    /// None admits the entire validated group. Otherwise the lowest rank wins.
    pub rank: Option<u32>,
}

impl DeliveryPlan {
    /// One group shares a due instant, recipient and inbox. Ranked groups
    /// are sorted strictly by rank. Both history and staging use this rule.
    pub fn admitted(group: &[Self]) -> &[Self] {
        if group.first().is_some_and(|d| d.rank.is_some()) {
            return &group[..1];
        }
        group
    }

    fn group(&self) -> (LogicalInstant, InstanceId, InboxId) {
        (self.available, self.recipient, self.inbox)
    }
}

/// Frozen initial queue. Per-run positions and publication belong to the runtime.
#[derive(Debug, Eq, PartialEq)]
pub struct SchedulePlan {
    deliveries: Box<[DeliveryPlan]>,
    by_inbox: Box<[usize]>,
}

impl SchedulePlan {
    /// Structural boundary for already authorised and type-checked use sites.
    /// Each delivery can be consumed only once. The plan must be in due order.
    pub fn from_parts(deliveries: Box<[DeliveryPlan]>) -> Option<Self> {
        if deliveries.iter().any(|d| d.occurred > d.available) {
            return None;
        }
        let mut ids: Vec<_> = deliveries.iter().map(|d| d.id).collect();
        ids.sort_unstable();
        if ids.windows(2).any(|p| p[0] == p[1]) {
            return None;
        }
        drop(ids);
        for pair in deliveries.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if a.group() > b.group() {
                return None;
            }
            if a.group() == b.group() {
                match (a.rank, b.rank) {
                    (None, None) if a.id < b.id => {}
                    (Some(x), Some(y)) if x < y => {}
                    _ => return None,
                }
            }
        }
        // Each inbox's visible deliveries in calendar order. Equal-time
        // ranks have already been checked, so only the first can be visible.
        let mut by_inbox = Vec::with_capacity(deliveries.len());
        let mut start = 0;
        for group in deliveries.chunk_by(|a, b| a.group() == b.group()) {
            let count = DeliveryPlan::admitted(group).len();
            by_inbox.extend(start..start + count);
            start += group.len();
        }
        by_inbox.sort_unstable_by_key(|&i| (deliveries[i].recipient, deliveries[i].inbox, i));
        Some(Self {
            deliveries,
            by_inbox: by_inbox.into_boxed_slice(),
        })
    }

    pub fn deliveries(&self) -> &[DeliveryPlan] {
        &self.deliveries
    }

    /// Calendar offsets, in order, for this recipient and inbox only.
    pub fn inbox_offsets(&self, recipient: InstanceId, inbox: InboxId) -> &[usize] {
        let key = (recipient, inbox);
        let address = |&i: &usize| (self.deliveries[i].recipient, self.deliveries[i].inbox);
        let start = self.by_inbox.partition_point(|i| address(i) < key);
        let end = self.by_inbox.partition_point(|i| address(i) <= key);
        &self.by_inbox[start..end]
    }

    pub fn allocated_bytes(&self) -> usize {
        size_of_val(self.deliveries()) + size_of_val(&*self.by_inbox)
    }
}
