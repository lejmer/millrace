use millrace_core::{AccountId, ClaimId};
use millrace_execution_ir::{AdvanceSlot, SettlementPlan};

/// One entry represents both sides of the same outstanding principal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LoanPosition {
    pub debt: ClaimId,
    pub lender: AccountId,
    pub borrower: AccountId,
    pub principal_minor: i64,
}

/// Owned by one ledger. Approvals are scratch until the checked postings commit.
pub(crate) struct LoanBook {
    funded: Box<[u64]>,
    pub(crate) approved: Vec<AdvanceSlot>,
}

impl LoanBook {
    pub(crate) fn new(plan: &SettlementPlan) -> Self {
        Self {
            funded: vec![0; plan.advances().len().div_ceil(64)].into_boxed_slice(),
            approved: Vec::with_capacity(plan.max_advances()),
        }
    }

    pub(crate) fn fork(&self) -> Self {
        Self {
            funded: self.funded.clone(),
            approved: Vec::with_capacity(self.approved.capacity()),
        }
    }

    pub(crate) fn is_funded(&self, slot: AdvanceSlot) -> bool {
        self.funded[slot.index() / 64] & (1 << (slot.index() % 64)) != 0
    }

    pub(crate) fn publish(&mut self) {
        for &slot in &self.approved {
            self.funded[slot.index() / 64] |= 1 << (slot.index() % 64);
        }
    }

    pub(crate) fn position(
        &self,
        plan: &SettlementPlan,
        slot: AdvanceSlot,
    ) -> Option<LoanPosition> {
        let rule = plan.advances().get(slot.index())?;
        let principal_minor = if self.is_funded(slot) {
            rule.amount_minor(plan)
        } else {
            0
        };
        Some(LoanPosition {
            debt: rule.debt,
            lender: plan.accounts()[rule.lender.index()].id,
            borrower: plan.accounts()[rule.borrower.index()].id,
            principal_minor,
        })
    }

    pub(crate) fn principals<'a>(
        &'a self,
        plan: &'a SettlementPlan,
    ) -> impl Iterator<Item = i64> + 'a {
        plan.advances().iter().enumerate().map(move |(i, rule)| {
            if self.is_funded(AdvanceSlot::new(i).expect("checked advance count")) {
                rule.amount_minor(plan)
            } else {
                0
            }
        })
    }
}
