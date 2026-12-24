use millrace_core::{AccountId, ClaimId, DeliveryId, InboxId, InstanceId, OccurrenceId};
use millrace_symbols::{Currency, EventPayload, LogicalInstant};

use crate::{
    AccountSlot, ClaimSlot, DeliverySlot, NoticeSlot, ReaderSlot, SchedulePlan,
    schedule::due_prefix,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AccountPlan {
    pub id: AccountId,
    pub reader: Option<ReaderSlot>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NoticePlan {
    pub occurrence: OccurrenceId,
    pub delivery: DeliveryId,
    pub recipient: InstanceId,
    pub inbox: InboxId,
    pub claim: ClaimSlot,
    // Split the instant so the claim slot occupies the alignment gap.
    second: u64,
    batch: u32,
}

impl NoticePlan {
    pub fn new(
        claim: ClaimSlot,
        occurrence: OccurrenceId,
        delivery: DeliveryId,
        recipient: InstanceId,
        inbox: InboxId,
        available: LogicalInstant,
    ) -> Self {
        Self {
            claim,
            occurrence,
            delivery,
            recipient,
            inbox,
            second: available.second,
            batch: available.batch,
        }
    }

    pub fn available(&self) -> LogicalInstant {
        LogicalInstant {
            second: self.second,
            batch: self.batch,
        }
    }

    pub fn order_key(&self) -> (LogicalInstant, InstanceId, InboxId, DeliveryId) {
        (self.available(), self.recipient, self.inbox, self.delivery)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClaimPlan {
    pub id: ClaimId,
    pub payer: AccountSlot,
    pub payee: AccountSlot,
    pub amount_minor: i64,
    pub priority: Option<u32>,
    pub notice: Option<NoticeSlot>,
}

/// The calendar owns the occurrence, delivery identity and actual request time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RequestPlan {
    pub delivery: DeliverySlot,
    pub claim: ClaimSlot,
}

/// Accounts and claims are in stable ID order. Reader rows follow account
/// order. Notice slots follow delivery order, independent of payment order.
#[derive(Debug, Eq, PartialEq)]
pub struct SettlementTables {
    pub accounts: Box<[AccountPlan]>,
    pub readers: Box<[InstanceId]>,
    pub claims: Box<[ClaimPlan]>,
    pub notices: Box<[NoticePlan]>,
    pub requests: Box<[RequestPlan]>,
}

/// A validated calendar and fixed ledger topology shared by experiments.
#[derive(Debug, Eq, PartialEq)]
pub struct SettlementPlan {
    schedule: SchedulePlan,
    currency: Currency,
    owner: InstanceId,
    tables: SettlementTables,
    max_requests: usize,
    max_payments: usize,
    notices_follow_requests: bool,
    pub(super) advances: crate::advance::Advances,
}

impl SettlementPlan {
    /// Lowering supplies authorised uses in time, payer and priority order.
    /// The semantic checker owns permissions and notice identity validation.
    pub fn from_parts(
        schedule: SchedulePlan,
        currency: Currency,
        owner: InstanceId,
        request_inbox: InboxId,
        tables: SettlementTables,
    ) -> Option<Self> {
        let accounts = &tables.accounts;
        let claims = &tables.claims;
        if [accounts.len(), claims.len(), schedule.deliveries().len()]
            .into_iter()
            .any(|len| u32::try_from(len).is_err())
            || accounts.windows(2).any(|p| p[0].id >= p[1].id)
            || claims.windows(2).any(|p| p[0].id >= p[1].id)
            || !accounts
                .iter()
                .filter_map(|a| a.reader.map(ReaderSlot::index))
                .eq(0..tables.readers.len())
        {
            return None;
        }
        let mut routes = 0;
        for claim in claims {
            if claim.payer == claim.payee
                || claim.amount_minor <= 0
                || claim.payer.index() >= accounts.len()
                || claim.payee.index() >= accounts.len()
            {
                return None;
            }
            routes += usize::from(claim.notice.is_some());
        }
        // Every route must point back to its own unique slot. Equal counts
        // then rule out orphaned or extra claim references.
        if routes != tables.notices.len() {
            return None;
        }
        let mut previous = None;
        for (index, notice) in tables.notices.iter().enumerate() {
            let key = notice.order_key();
            if previous.is_some_and(|p| p >= key)
                || claims.get(notice.claim.index())?.notice?.index() != index
            {
                return None;
            }
            previous = Some(key);
        }
        let (max_requests, max_payments) =
            validate_requests(&schedule, owner, request_inbox, &tables)?;
        // Both tables are time ordered. For disjoint windows even a
        // permuted notice route cannot precede the payment that issues it.
        let notices_follow_requests = match (tables.requests.last(), tables.notices.first()) {
            (Some(last), Some(first)) => {
                schedule.deliveries()[last.delivery.index()].available < first.available()
            }
            _ => true,
        };
        Some(Self {
            schedule,
            currency,
            owner,
            tables,
            max_requests,
            max_payments,
            notices_follow_requests,
            advances: Default::default(),
        })
    }

    pub fn schedule(&self) -> &SchedulePlan {
        &self.schedule
    }
    pub fn currency(&self) -> Currency {
        self.currency
    }
    pub fn owner(&self) -> InstanceId {
        self.owner
    }
    pub fn tables(&self) -> &SettlementTables {
        &self.tables
    }
    pub fn accounts(&self) -> &[AccountPlan] {
        &self.tables.accounts
    }
    pub fn can_read_balance(&self, reader: InstanceId, slot: AccountSlot) -> bool {
        self.accounts().get(slot.index()).is_some_and(|a| {
            reader == self.owner()
                || a.reader
                    .is_some_and(|s| self.tables.readers[s.index()] == reader)
        })
    }
    pub fn claims(&self) -> &[ClaimPlan] {
        &self.tables.claims
    }
    pub fn requests(&self) -> &[RequestPlan] {
        &self.tables.requests
    }
    /// Contiguous uses at the current cursor. Probe exponentially so a
    /// small batch never searches the remaining calendar. The hot loop
    /// then reads compact request slots without streaming all deliveries.
    #[inline]
    pub fn requests_at(&self, cursor: usize, at: LogicalInstant) -> &[RequestPlan] {
        let requests = &self.requests()[cursor..];
        let calendar = self.schedule.deliveries();
        let due = |r: &RequestPlan| calendar[r.delivery.index()].available == at;
        if !requests.first().is_some_and(due) {
            return &[];
        }
        due_prefix(requests, self.max_requests == 1, due)
    }

    pub fn max_requests(&self) -> usize {
        self.max_requests
    }
    /// Largest number of distinct claims due at a single instant.
    pub fn max_payments(&self) -> usize {
        self.max_payments
    }
    pub fn notice_capacity(&self) -> usize {
        self.tables.notices.len()
    }

    /// True when every possible payment precedes every notice route.
    pub fn notices_follow_requests(&self) -> bool {
        self.notices_follow_requests
    }
    pub fn account_slot(&self, id: AccountId) -> Option<AccountSlot> {
        self.accounts()
            .binary_search_by_key(&id, |a| a.id)
            .ok()
            .and_then(AccountSlot::new)
    }
    pub fn claim_slot(&self, id: ClaimId) -> Option<ClaimSlot> {
        self.claims()
            .binary_search_by_key(&id, |c| c.id)
            .ok()
            .and_then(ClaimSlot::new)
    }
    pub fn allocated_bytes(&self) -> usize {
        self.schedule.allocated_bytes()
            + size_of_val(self.accounts())
            + size_of_val(self.claims())
            + size_of_val(self.requests())
            + size_of_val(self.advances())
            + size_of_val(&*self.advances.by_debt)
            + size_of_val(&*self.tables.readers)
            + size_of_val(&*self.tables.notices)
    }
}

// Strict order makes repeated uses of one delivery impossible. Together
// with membership and equal counts this proves exact calendar coverage.
fn validate_requests(
    schedule: &SchedulePlan,
    owner: InstanceId,
    inbox: InboxId,
    tables: &SettlementTables,
) -> Option<(usize, usize)> {
    if schedule.inbox_offsets(owner, inbox).len() != tables.requests.len() {
        return None;
    }
    let mut previous: Option<(
        LogicalInstant,
        AccountSlot,
        Option<u32>,
        ClaimSlot,
        DeliveryId,
    )> = None;
    let mut width = 0;
    let mut maximum = 0;
    let mut distinct = 0;
    let mut max_payments = 0;
    for r in &tables.requests {
        let c = tables.claims.get(r.claim.index())?;
        let d = schedule.deliveries().get(r.delivery.index())?;
        if d.recipient != owner
            || d.inbox != inbox
            || d.rank.is_some()
            || d.payload != EventPayload::Claim(c.id)
        {
            return None;
        }
        let key = (d.available, c.payer, c.priority, r.claim, d.id);
        if let Some((at, payer, priority, claim, id)) = previous {
            if (at, payer, priority, claim, id) >= key {
                return None;
            }
            if at != d.available {
                width = 0;
                distinct = 0;
            } else if payer == c.payer
                && claim != r.claim
                && (priority.is_none() || priority == c.priority)
            {
                return None;
            }
        }
        // Uses of one claim are adjacent within an instant.
        if previous.is_none_or(|(at, _, _, claim, _)| at != d.available || claim != r.claim) {
            distinct += 1;
            max_payments = max_payments.max(distinct);
        }
        previous = Some(key);
        width += 1;
        maximum = maximum.max(width);
    }
    Some((maximum, max_payments))
}
