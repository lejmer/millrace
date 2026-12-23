use millrace_core::{InboxId, InstanceId};
use millrace_execution_ir::{DeliveryPlan, SchedulePlan};
use millrace_symbols::LogicalInstant;

/// One run over a finite calendar of external occurrences.
/// Future messages live in the shared plan, never in an agent's inbox.
pub struct EventQueue<'plan> {
    plan: &'plan SchedulePlan,
    consumed: usize,
    latest: Option<EventBatch<'plan>>,
}

impl<'plan> EventQueue<'plan> {
    pub fn new(plan: &'plan SchedulePlan) -> Self {
        Self {
            plan,
            consumed: 0,
            latest: None,
        }
    }

    #[inline]
    pub fn next_instant(&self) -> Option<LogicalInstant> {
        self.plan
            .deliveries()
            .get(self.consumed)
            .map(|d| d.available)
    }

    pub fn pending(&self) -> usize {
        self.plan.deliveries().len() - self.consumed
    }

    pub fn sequence(&self) -> u64 {
        self.latest.map_or(0, |batch| batch.sequence)
    }

    pub fn latest(&self) -> Option<EventBatch<'plan>> {
        self.latest
    }

    /// Committed observations only. Never scans unrelated deliveries.
    pub fn inbox(
        &self,
        recipient: InstanceId,
        inbox: InboxId,
    ) -> impl DoubleEndedIterator<Item = &'plan DeliveryPlan> + ExactSizeIterator {
        let plan = self.plan;
        let offsets = plan.inbox_offsets(recipient, inbox);
        let end = offsets.partition_point(|&i| i < self.consumed);
        offsets[..end].iter().map(move |&i| &plan.deliveries()[i])
    }

    /// Freeze all work at the earliest logical instant, up to and including
    /// the specified economic second. Later batches at that second stay due.
    #[inline]
    pub fn stage_next(&mut self, through_second: u64) -> Option<StagedBatch<'_, 'plan>> {
        let instant = self.next_instant()?;
        if instant.second > through_second {
            return None;
        }
        Some(self.stage_at(instant))
    }

    /// The caller has already selected the next external instant.
    #[inline]
    pub(crate) fn stage_at(&mut self, instant: LogicalInstant) -> StagedBatch<'_, 'plan> {
        debug_assert_eq!(self.next_instant(), Some(instant));
        let pending = &self.plan.deliveries()[self.consumed..];
        let count = pending
            .iter()
            .take_while(|d| d.available == instant)
            .count();
        StagedBatch { queue: self, count }
    }
}

/// Dropping an attempt discards it. No delivery or cursor changes before commit.
#[must_use]
pub struct StagedBatch<'queue, 'plan> {
    queue: &'queue mut EventQueue<'plan>,
    count: usize,
}

impl<'plan> StagedBatch<'_, 'plan> {
    pub fn instant(&self) -> LogicalInstant {
        self.due()[0].available
    }

    pub(crate) fn due(&self) -> &'plan [DeliveryPlan] {
        let start = self.queue.consumed;
        &self.queue.plan.deliveries()[start..start + self.count]
    }

    /// Only this batch's accepted messages. A participant receives its
    /// own slice, never the queue or the privileged conflict records.
    pub fn inbox(&self, recipient: InstanceId, inbox: InboxId) -> &[DeliveryPlan] {
        visible(self.due(), recipient, inbox)
    }

    /// Publish once. The sequence cannot overflow because each commit
    /// consumes at least one entry from a finite in-memory slice.
    #[inline]
    pub fn commit(self) -> EventBatch<'plan> {
        let queue = self.queue;
        let start = queue.consumed;
        let end = start + self.count;
        let batch = EventBatch {
            sequence: queue.sequence() + 1,
            due: &queue.plan.deliveries()[start..end],
        };
        queue.consumed = end;
        queue.latest = Some(batch);
        batch
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EventBatch<'plan> {
    sequence: u64,
    due: &'plan [DeliveryPlan],
}

impl<'plan> EventBatch<'plan> {
    pub fn instant(&self) -> LogicalInstant {
        self.due[0].available
    }

    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    pub fn inbox(&self, recipient: InstanceId, inbox: InboxId) -> &'plan [DeliveryPlan] {
        visible(self.due, recipient, inbox)
    }

    /// Privileged trace, including contenders excluded by the rank rule.
    pub fn deliveries(&self) -> &'plan [DeliveryPlan] {
        self.due
    }
}

#[inline]
pub(crate) fn visible(
    due: &[DeliveryPlan],
    recipient: InstanceId,
    inbox: InboxId,
) -> &[DeliveryPlan] {
    let key = (recipient, inbox);
    if let [only] = due {
        return if (only.recipient, only.inbox) == key {
            due
        } else {
            &[]
        };
    }
    let start = due.partition_point(|d| (d.recipient, d.inbox) < key);
    let end = due.partition_point(|d| (d.recipient, d.inbox) <= key);
    DeliveryPlan::admitted(&due[start..end])
}
