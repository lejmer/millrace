use millrace_execution_ir::{
    AccountPlan, AccountSlot, ClaimPlan, ClaimSlot, NoticePlan, RequestPlan, SettlementPlan,
};
use millrace_type_checker::ValidatedSettlement;

use crate::lower_to_schedule_plan;

pub fn lower_to_settlement_plan(checked: &ValidatedSettlement<'_>) -> SettlementPlan {
    let ledger = checked.ledger();
    let accounts: Box<[_]> = ledger
        .accounts
        .iter()
        .map(|(&id, a)| AccountPlan {
            id,
            opening_minor: a.opening_minor,
            reader: a.reader,
        })
        .collect();
    let account = |id| {
        AccountSlot(
            accounts
                .binary_search_by_key(&id, |a| a.id)
                .expect("validated account"),
        )
    };
    let claims: Box<[_]> = ledger
        .claims
        .iter()
        .map(|(&id, c)| ClaimPlan {
            id,
            payer: account(c.payer),
            payee: account(c.payee),
            amount_minor: c.amount_minor,
            priority: c.priority,
            notice: c.notice.map(|n| NoticePlan {
                occurrence: n.occurrence,
                delivery: n.delivery,
                inbox: n.inbox,
                available: n.available,
                recipient: checked.notice_recipient(id).expect("validated route"),
            }),
        })
        .collect();
    let requests = checked
        .requests()
        .iter()
        .map(|r| RequestPlan {
            at: r.at,
            delivery: r.delivery,
            occurrence: r.occurrence,
            claim: ClaimSlot(
                claims
                    .binary_search_by_key(&r.claim, |c| c.id)
                    .expect("validated claim"),
            ),
        })
        .collect();
    SettlementPlan::from_parts(
        lower_to_schedule_plan(checked.schedule()),
        ledger.currency,
        checked.owner(),
        ledger.requests,
        accounts,
        claims,
        requests,
    )
    .expect("validated ledger layout and payment order")
}
