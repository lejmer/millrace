use crate::{AccountSlot, AdvanceSlot, DeliveryPlan, DeliverySlot, NoticeSlot, SettlementPlan};
use millrace_core::{ClaimId, DeliveryId, InboxId, OccurrenceId};
use millrace_symbols::{EventPayload, LogicalInstant};

/// Only observations supplied by the settlement run can reach a guard.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MoneyReadPlan {
    DeliveredMoney,
    PreBalance(AccountSlot),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdvanceGuardPlan {
    Notice {
        route: NoticeSlot,
        disclosed: bool,
    },
    Greater {
        left: MoneyReadPlan,
        right: MoneyReadPlan,
    },
}

/// Amount, parties and request time follow from the admitted offer.
/// This table is ordered by offer time and then request address and ID.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdvancePlan {
    pub debt: ClaimId,
    pub lender: AccountSlot,
    pub borrower: AccountSlot,
    pub offer: DeliverySlot,
    pub guard: AdvanceGuardPlan,
    pub request: OccurrenceId,
    pub delivery: DeliveryId,
    pub inbox: InboxId,
}

impl AdvancePlan {
    #[inline]
    pub fn response_time(&self, plan: &SettlementPlan) -> LogicalInstant {
        plan.schedule().deliveries()[self.offer.index()]
            .available
            .next_batch()
            .expect("checked successor")
    }

    #[inline]
    pub fn request_delivery(&self, plan: &SettlementPlan) -> DeliveryPlan {
        let offer = plan.schedule().deliveries()[self.offer.index()];
        DeliveryPlan {
            id: self.delivery,
            occurrence: self.request,
            source: offer.recipient,
            occurred: offer.available,
            payload: offer.payload,
            recipient: offer.source,
            inbox: self.inbox,
            available: self.response_time(plan),
            rank: None,
        }
    }

    #[inline]
    pub fn amount_minor(&self, plan: &SettlementPlan) -> i64 {
        let EventPayload::Money { minor_units, .. } =
            plan.schedule().deliveries()[self.offer.index()].payload
        else {
            unreachable!("validated money offer")
        };
        minor_units
    }
}

#[derive(Default, Debug, Eq, PartialEq)]
pub(super) struct Advances {
    pub rows: Box<[AdvancePlan]>,
    pub by_debt: Box<[AdvanceSlot]>,
    pub width: usize,
}

impl SettlementPlan {
    /// Structural boundary for authorised offers. No request is present
    /// in the external calendar. Its identities are reserved by validation.
    pub fn with_advances(mut self, mut rows: Box<[AdvancePlan]>) -> Option<Self> {
        if rows.is_empty() {
            return Some(self);
        }
        if !self.advances().is_empty() || u32::try_from(rows.len()).is_err() {
            return None;
        }
        let calendar = self.schedule().deliveries();
        for row in &rows {
            let offer = calendar.get(row.offer.index())?;
            match row.guard {
                AdvanceGuardPlan::Notice { route, .. } => {
                    let notice = self.tables().notices.get(route.index())?;
                    if notice.recipient != offer.recipient
                        || self.claims()[notice.claim.index()].payee != row.borrower
                    {
                        return None;
                    }
                }
                AdvanceGuardPlan::Greater { left, right } => {
                    for read in [left, right] {
                        if let MoneyReadPlan::PreBalance(slot) = read
                            && !self.can_read_balance(offer.recipient, slot)
                        {
                            return None;
                        }
                    }
                }
            }
            if row.lender == row.borrower
                || row.lender.index() >= self.accounts().len()
                || row.borrower.index() >= self.accounts().len()
                || self.claim_slot(row.debt).is_some()
                || offer.rank.is_some()
                || offer.available.next_batch().is_none()
                || offer.occurred >= offer.available
                || !matches!(offer.payload, EventPayload::Money { currency, minor_units } if currency == self.currency() && minor_units > 0)
            {
                return None;
            }
        }
        let key = |r: &AdvancePlan| {
            let d = calendar[r.offer.index()];
            (d.available, d.source, r.inbox, r.delivery)
        };
        rows.sort_unstable_by_key(key);
        let mut index: Box<[_]> = (0..rows.len())
            .map(|i| AdvanceSlot::new(i).unwrap())
            .collect();
        index.sort_unstable_by_key(|s| calendar[rows[s.index()].offer.index()].occurrence.0);
        if index.windows(2).any(|p| {
            calendar[rows[p[0].index()].offer.index()].occurrence
                == calendar[rows[p[1].index()].offer.index()].occurrence
        }) {
            return None;
        }
        index.sort_unstable_by_key(|s| {
            let r = rows[s.index()];
            (r.response_time(&self), r.lender)
        });
        let mut last = None;
        for slot in &index {
            let r = &rows[slot.index()];
            let payment = (r.response_time(&self), r.lender);
            if Some(payment) == last
                || self
                    .requests()
                    .binary_search_by_key(&payment, |p| {
                        (
                            calendar[p.delivery.index()].available,
                            self.claims()[p.claim.index()].payer,
                        )
                    })
                    .is_ok()
            {
                return None;
            }
            last = Some(payment);
        }
        index.sort_unstable_by_key(|s| rows[s.index()].debt);
        if index
            .windows(2)
            .any(|p| rows[p[0].index()].debt == rows[p[1].index()].debt)
        {
            return None;
        }
        let width = rows
            .chunk_by(|a, b| key(a).0 == key(b).0)
            .map(|g| g.len())
            .max()?;
        self.advances = Advances {
            rows,
            by_debt: index,
            width,
        };
        Some(self)
    }

    pub fn advances(&self) -> &[AdvancePlan] {
        &self.advances.rows
    }

    pub fn advance_slot(&self, debt: ClaimId) -> Option<AdvanceSlot> {
        let slots = &self.advances.by_debt;
        let i = slots
            .binary_search_by_key(&debt, |s| self.advances()[s.index()].debt)
            .ok()?;
        Some(slots[i])
    }

    pub fn max_advances(&self) -> usize {
        self.advances.width
    }
}
