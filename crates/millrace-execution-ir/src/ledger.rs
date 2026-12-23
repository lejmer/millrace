use crate::SchedulePlan;
use millrace_core::{AccountId, ClaimId, DeliveryId, InboxId, InstanceId, OccurrenceId};
use millrace_symbols::{Currency, EventPayload, LogicalInstant};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct AccountSlot(pub usize);
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct ClaimSlot(pub usize);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AccountPlan {
    pub id: AccountId,
    pub opening_minor: i64,
    pub reader: Option<InstanceId>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NoticePlan {
    pub occurrence: OccurrenceId,
    pub delivery: DeliveryId,
    pub recipient: InstanceId,
    pub inbox: InboxId,
    pub available: LogicalInstant,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClaimPlan {
    pub id: ClaimId,
    pub payer: AccountSlot,
    pub payee: AccountSlot,
    pub amount_minor: i64,
    pub priority: Option<u32>,
    pub notice: Option<NoticePlan>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RequestPlan {
    pub at: LogicalInstant,
    pub delivery: DeliveryId,
    pub occurrence: OccurrenceId,
    pub claim: ClaimSlot,
}

/// A validated calendar and its fixed ledger topology. Only the runtime
/// can issue a reserved notice, at most once per discharged claim.
#[derive(Debug, Eq, PartialEq)]
pub struct SettlementPlan {
    schedule: SchedulePlan,
    currency: Currency,
    owner: InstanceId,
    accounts: Box<[AccountPlan]>,
    claims: Box<[ClaimPlan]>,
    requests: Box<[RequestPlan]>,
    max_requests: usize,
    notice_capacity: usize,
}

impl SettlementPlan {
    /// Lowering supplies authorised requests in time, payer and priority order.
    /// Slots index the ID-sorted account and claim tables.
    pub fn from_parts(
        schedule: SchedulePlan,
        currency: Currency,
        owner: InstanceId,
        request_inbox: InboxId,
        accounts: Box<[AccountPlan]>,
        claims: Box<[ClaimPlan]>,
        requests: Box<[RequestPlan]>,
    ) -> Option<Self> {
        if accounts.iter().any(|a| a.opening_minor < 0)
            || accounts.windows(2).any(|p| p[0].id >= p[1].id)
            || claims.windows(2).any(|p| p[0].id >= p[1].id)
            || claims.iter().any(|c| {
                c.payer == c.payee
                    || c.amount_minor <= 0
                    || c.payer.0 >= accounts.len()
                    || c.payee.0 >= accounts.len()
            })
            || !valid_requests(&schedule, owner, request_inbox, &claims, &requests)
        {
            return None;
        }
        let max_requests = requests
            .chunk_by(|a, b| a.at == b.at)
            .map(<[_]>::len)
            .max()
            .unwrap_or(0);
        let notice_capacity = claims.iter().filter(|c| c.notice.is_some()).count();
        Some(Self {
            schedule,
            currency,
            owner,
            accounts,
            claims,
            requests,
            max_requests,
            notice_capacity,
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
    pub fn accounts(&self) -> &[AccountPlan] {
        &self.accounts
    }
    pub fn claims(&self) -> &[ClaimPlan] {
        &self.claims
    }
    pub fn requests(&self) -> &[RequestPlan] {
        &self.requests
    }
    pub fn max_requests(&self) -> usize {
        self.max_requests
    }
    pub fn notice_capacity(&self) -> usize {
        self.notice_capacity
    }
    pub fn account_slot(&self, id: AccountId) -> Option<AccountSlot> {
        self.accounts
            .binary_search_by_key(&id, |a| a.id)
            .ok()
            .map(AccountSlot)
    }
    pub fn claim_slot(&self, id: ClaimId) -> Option<ClaimSlot> {
        self.claims
            .binary_search_by_key(&id, |c| c.id)
            .ok()
            .map(ClaimSlot)
    }
    pub fn allocated_bytes(&self) -> usize {
        self.schedule.allocated_bytes()
            + size_of_val(self.accounts())
            + size_of_val(self.claims())
            + size_of_val(self.requests())
    }
}

// Ensure every posting has exactly one matching external use. The semantic
// checker owns source permissions, currency, route and notice declarations.
fn valid_requests(
    schedule: &SchedulePlan,
    owner: InstanceId,
    inbox: InboxId,
    claims: &[ClaimPlan],
    requests: &[RequestPlan],
) -> bool {
    let offsets = schedule.inbox_offsets(owner, inbox);
    if offsets.len() != requests.len() {
        return false;
    }
    let mut previous: Option<(
        LogicalInstant,
        AccountSlot,
        Option<u32>,
        ClaimSlot,
        DeliveryId,
    )> = None;
    for r in requests {
        let Some(c) = claims.get(r.claim.0) else {
            return false;
        };
        let key = (r.at, c.payer, c.priority, r.claim, r.delivery);
        if let Some(last) = previous {
            if last >= key {
                return false;
            }
            if last.0 == r.at
                && last.1 == c.payer
                && last.3 != r.claim
                && (last.2.is_none() || last.2 == c.priority)
            {
                return false;
            }
        }
        previous = Some(key);
        let Ok(i) = offsets.binary_search_by_key(&(r.at, r.delivery), |&offset| {
            let d = &schedule.deliveries()[offset];
            (d.available, d.id)
        }) else {
            return false;
        };
        let d = &schedule.deliveries()[offsets[i]];
        if d.rank.is_some()
            || d.occurrence != r.occurrence
            || d.payload != EventPayload::Claim(c.id)
        {
            return false;
        }
    }
    true
}
