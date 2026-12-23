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

/// Private principal state for plans with advance rules. The scheduler
/// publishes this book alongside its matching ledger and request queue.
pub struct LoanBook<'plan> {
    pub(crate) plan: &'plan SettlementPlan,
    funded: Box<[u64]>,
    pub(crate) approved: Vec<AdvanceSlot>,
}

impl<'plan> LoanBook<'plan> {
    pub fn new(plan: &'plan SettlementPlan) -> Self {
        Self {
            plan,
            funded: vec![0; plan.advances().len().div_ceil(64)].into_boxed_slice(),
            approved: Vec::with_capacity(plan.max_advances()),
        }
    }

    pub(crate) fn is_funded(&self, slot: AdvanceSlot) -> bool {
        self.funded[slot.index() / 64] & (1 << (slot.index() % 64)) != 0
    }

    pub fn publish(&mut self) {
        for &slot in &self.approved {
            self.funded[slot.index() / 64] |= 1 << (slot.index() % 64);
        }
    }

    pub fn position(&self, slot: AdvanceSlot) -> LoanPosition {
        let rule = &self.plan.advances()[slot.index()];
        let principal_minor = if self.is_funded(slot) {
            rule.amount_minor(self.plan)
        } else {
            0
        };
        LoanPosition {
            debt: rule.debt,
            lender: self.plan.accounts()[rule.lender.index()].id,
            borrower: self.plan.accounts()[rule.borrower.index()].id,
            principal_minor,
        }
    }

    pub fn principals(&self) -> impl Iterator<Item = i64> + '_ {
        self.plan.advances().iter().enumerate().map(|(i, rule)| {
            if self.is_funded(AdvanceSlot::new(i).expect("checked advance count")) {
                rule.amount_minor(self.plan)
            } else {
                0
            }
        })
    }

    pub fn loan(&self, id: ClaimId) -> Option<LoanPosition> {
        Some(self.position(self.plan.advance_slot(id)?))
    }
}
