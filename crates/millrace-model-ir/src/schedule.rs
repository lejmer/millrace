use millrace_core::{DeliveryId, InboxId, InstanceId, OccurrenceId};
use millrace_symbols::{EventPayload, EventType, InboxPolicy, LogicalInstant};
use std::collections::{BTreeMap, BTreeSet};

/// External facts on a fixed calendar. Deliveries can refer forward to
/// occurrences and inboxes that the frontend has not yet declared.
#[derive(Debug, Default)]
pub struct ScheduleIr {
    pub inboxes: BTreeMap<InboxId, InboxIr>,
    pub occurrences: BTreeMap<OccurrenceId, OccurrenceIr>,
    pub deliveries: BTreeMap<DeliveryId, DeliveryIr>,
}

#[derive(Debug)]
pub struct InboxIr {
    pub recipient: InstanceId,
    pub sources: BTreeSet<InstanceId>,
    pub payload: EventType,
    pub policy: InboxPolicy,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OccurrenceIr {
    pub source: InstanceId,
    pub at: LogicalInstant,
    pub payload: EventPayload,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeliveryIr {
    pub occurrence: OccurrenceId,
    pub inbox: InboxId,
    pub available: LogicalInstant,
    pub rank: Option<u64>,
}
