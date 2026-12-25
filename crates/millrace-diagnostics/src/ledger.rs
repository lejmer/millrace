use millrace_core::{AccountId, ClaimId, DeliveryId, InboxId, OccurrenceId};
use millrace_symbols::LogicalInstant;
use std::{error::Error, fmt};

use crate::ScheduleError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LedgerError {
    Schedule(ScheduleError),
    MissingLedger,
    InvalidOffer(ClaimId),
    InvalidNoticeGuard(ClaimId),
    InvalidGuardRead {
        debt: ClaimId,
        source: millrace_symbols::ObservationSource,
    },
    UnsupportedResponse {
        debt: ClaimId,
        batches: u32,
    },
    InvalidDrawInbox(ClaimId),
    DuplicateClaim(ClaimId),
    CompetingAdvance {
        debt: ClaimId,
        payer: AccountId,
        at: LogicalInstant,
    },
    TooManyAccounts(usize),
    TooManyClaims(usize),
    TooManyDeliveries(usize),
    InvalidRequestInbox(InboxId),
    NegativeOpening(AccountId),
    InvalidAmount(ClaimId),
    SameAccount(ClaimId),
    UnknownAccount {
        claim: ClaimId,
        account: AccountId,
    },
    UnknownClaim {
        delivery: DeliveryId,
        claim: ClaimId,
    },
    InvalidNoticeInbox {
        claim: ClaimId,
        inbox: InboxId,
    },
    ExternalNotice {
        delivery: DeliveryId,
        inbox: InboxId,
    },
    DuplicateOccurrence(OccurrenceId),
    DuplicateDelivery(DeliveryId),
    AmbiguousPriority {
        payer: AccountId,
        at: LogicalInstant,
        first: ClaimId,
        second: ClaimId,
    },
}

impl fmt::Display for LedgerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid ledger {self:?}")
    }
}

impl Error for LedgerError {}
