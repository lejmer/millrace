use crate::Currency;
use millrace_core::ClaimId;

/// Exact seconds from scenario start, then the batch within that second.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct LogicalInstant {
    pub second: u64,
    pub batch: u64,
}

impl LogicalInstant {
    /// Immediate successor within this second. Never roll over to another second.
    #[inline]
    pub fn next_batch(self) -> Option<Self> {
        Some(Self {
            second: self.second,
            batch: self.batch.checked_add(1)?,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EventType {
    Claim,
    Money(Currency),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EventPayload {
    Claim(ClaimId),
    Money {
        currency: Currency,
        minor_units: i64,
    },
}

impl EventPayload {
    pub fn ty(self) -> EventType {
        match self {
            Self::Claim(_) => EventType::Claim,
            Self::Money { currency, .. } => EventType::Money(currency),
        }
    }
}

/// Multiplicity is local to one inbox at one logical instant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InboxPolicy {
    /// At most one message per logical instant. Reject ambiguous schedules.
    Single,
    /// All messages are visible. Their presentation order carries no priority.
    Collect,
    /// Exactly one message is visible when any are due. Lowest rank wins.
    FirstByRank,
}

/// Origin of a delivery-triggered observation. Balance reads
/// precede every posting at the delivery's logical instant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationSource {
    PreBalance(millrace_core::AccountId),
    DeliveredMoney,
    External,
    Intervention,
}

impl ObservationSource {
    pub fn is_derived(self) -> bool {
        matches!(self, Self::PreBalance(_) | Self::DeliveredMoney)
    }
}
