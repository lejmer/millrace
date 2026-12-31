use std::collections::BTreeMap;

use millrace_core::{AccountId, ClaimId, DeliveryId, InboxId, InstanceId, OccurrenceId};
use millrace_symbols::{Currency, LogicalInstant, ObservationSource};

/// A closed, single-currency ledger. Only claim references delivered to
/// the designated request inbox can initiate all-or-nothing settlement.
#[derive(Debug)]
pub struct LedgerIr {
    pub currency: Currency,
    pub requests: InboxId,
    pub accounts: BTreeMap<AccountId, AccountIr>,
    pub claims: BTreeMap<ClaimId, ClaimIr>,
    /// Reserved identities for debts created by successful advances.
    pub advances: BTreeMap<ClaimId, AdvanceIr>,
}

impl LedgerIr {
    /// Authored defaults in the stable account order used for binding.
    pub fn openings(&self) -> impl ExactSizeIterator<Item = (AccountId, i64)> + '_ {
        self.accounts.iter().map(|(&id, a)| (id, a.opening_minor))
    }

    pub fn new(currency: Currency, requests: InboxId) -> Self {
        Self {
            currency,
            requests,
            accounts: BTreeMap::new(),
            claims: BTreeMap::new(),
            advances: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AccountIr {
    pub opening_minor: i64,
    /// Optional contractual reader in addition to the ledger itself.
    pub reader: Option<InstanceId>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClaimIr {
    pub payer: AccountId,
    pub payee: AccountId,
    pub amount_minor: i64,
    /// Required for competing claims on the same payer. Lowest rank first.
    pub priority: Option<u32>,
    pub notice: Option<NoticeIr>,
}

/// Evaluated by the offer recipient at delivery. Money comparisons can
/// use the delivered offer and authorised pre-batch balances in ledger units.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdvanceGuardIr {
    Notice {
        claim: ClaimId,
        disclosed: bool,
    },
    Greater {
        left: ObservationSource,
        right: ObservationSource,
    },
}

/// Single-use offer. Its authorised money delivery specifies the amount,
/// lender and policy. Approval creates one reciprocal debt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdvanceIr {
    pub lender: AccountId,
    pub borrower: AccountId,
    pub offer: DeliveryId,
    pub guard: AdvanceGuardIr,
    /// Relative to offer delivery. Only the immediate successor is supported.
    pub response_batches: u64,
    pub request: OccurrenceId,
    pub delivery: DeliveryId,
    pub inbox: InboxId,
}

/// Reserve identities at authoring time. The occurrence is created only
/// by a successful settlement and carries its actual commit instant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NoticeIr {
    pub occurrence: OccurrenceId,
    pub delivery: DeliveryId,
    pub inbox: InboxId,
    pub available: LogicalInstant,
}
