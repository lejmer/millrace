use millrace_execution_ir::{
    AccountPlan, AccountSlot, ClaimPlan, ClaimSlot, DeliverySlot, NoticePlan, NoticeSlot,
    ReaderSlot, RequestPlan, SettlementPlan, SettlementTables,
};
use millrace_type_checker::ValidatedSettlement;

use crate::lower_to_schedule_plan;

pub fn lower_to_settlement_plan(checked: &ValidatedSettlement<'_>) -> SettlementPlan {
    let ledger = checked.ledger();
    let mut readers = Vec::with_capacity(checked.reader_count());
    let accounts: Box<[_]> = ledger
        .accounts
        .iter()
        .map(|(&id, a)| AccountPlan {
            id,
            reader: a.reader.map(|reader| {
                let slot = ReaderSlot::new(readers.len()).expect("validated account count");
                readers.push(reader);
                slot
            }),
        })
        .collect();
    let account = |id| {
        let index = accounts
            .binary_search_by_key(&id, |a| a.id)
            .expect("validated account");
        AccountSlot::new(index).expect("validated account count")
    };
    let mut notices = Vec::with_capacity(checked.notice_count());
    let claims: Box<[_]> = ledger
        .claims
        .iter()
        .map(|(&id, c)| ClaimPlan {
            id,
            payer: account(c.payer),
            payee: account(c.payee),
            amount_minor: c.amount_minor,
            priority: c.priority,
            notice: c.notice.map(|n| {
                let slot = NoticeSlot::new(notices.len()).expect("validated claim count");
                notices.push(NoticePlan {
                    occurrence: n.occurrence,
                    delivery: n.delivery,
                    inbox: n.inbox,
                    available: n.available,
                    recipient: checked.notice_recipient(n.inbox).expect("validated route"),
                });
                slot
            }),
        })
        .collect();
    let requests = checked
        .requests()
        .iter()
        .map(|r| {
            let index = claims
                .binary_search_by_key(&r.claim, |c| c.id)
                .expect("validated claim");
            RequestPlan {
                delivery: DeliverySlot::new(r.delivery_index).expect("validated delivery count"),
                claim: ClaimSlot::new(index).expect("validated claim count"),
            }
        })
        .collect();
    SettlementPlan::from_parts(
        lower_to_schedule_plan(checked.schedule()),
        ledger.currency,
        checked.owner(),
        ledger.requests,
        SettlementTables {
            accounts,
            readers: readers.into_boxed_slice(),
            claims,
            notices: notices.into_boxed_slice(),
            requests,
        },
    )
    .expect("validated ledger layout and payment order")
}
