use millrace_core::{DeliveryId, InboxId, InstanceId, OccurrenceId};
use millrace_symbols::{EventType, LogicalInstant};
use std::{error::Error, fmt};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleError {
    UnknownOccurrence {
        delivery: DeliveryId,
        occurrence: OccurrenceId,
    },
    UnknownInbox {
        delivery: DeliveryId,
        inbox: InboxId,
    },
    UnauthorisedSource {
        delivery: DeliveryId,
        inbox: InboxId,
        source: InstanceId,
    },
    IncompatiblePayload {
        delivery: DeliveryId,
        occurrence: OccurrenceId,
        inbox: InboxId,
        expected: EventType,
        actual: EventType,
    },
    PrematureDelivery {
        delivery: DeliveryId,
        occurrence: OccurrenceId,
        occurred: LogicalInstant,
        available: LogicalInstant,
    },
    MissingRank {
        delivery: DeliveryId,
        inbox: InboxId,
    },
    UnexpectedRank {
        delivery: DeliveryId,
        inbox: InboxId,
    },
    MultipleDeliveries {
        inbox: InboxId,
        first: DeliveryId,
        second: DeliveryId,
    },
    AmbiguousRank {
        inbox: InboxId,
        first: DeliveryId,
        second: DeliveryId,
        rank: u32,
    },
}

impl fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid event schedule {self:?}")
    }
}

impl Error for ScheduleError {}
