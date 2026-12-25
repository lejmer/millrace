use super::Notices;
use millrace_execution_ir::{AdvanceGuardPlan, AdvancePlan, MoneyReadPlan, SettlementPlan};
use millrace_symbols::LogicalInstant;

/// Offer delivery is the observation boundary. Notices due now are visible,
/// while balances still precede all postings at this instant.
#[inline]
pub(super) fn permits(
    rule: &AdvancePlan,
    plan: &SettlementPlan,
    notices: &Notices<'_>,
    balances: &[i64],
    at: LogicalInstant,
) -> bool {
    match rule.guard {
        AdvanceGuardPlan::Notice { route, disclosed } => notices.disclosed(route, at) == disclosed,
        AdvanceGuardPlan::Greater { left, right } => {
            let read = |source| match source {
                MoneyReadPlan::DeliveredMoney => rule.amount_minor(plan),
                MoneyReadPlan::PreBalance(slot) => balances[slot.index()],
            };

            read(left) > read(right)
        }
    }
}
