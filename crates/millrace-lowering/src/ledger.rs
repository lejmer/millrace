use millrace_execution_ir::{
    AccountPlan, AccountSlot, AdvanceGuardPlan, AdvancePlan, ClaimPlan, ClaimSlot, DeliverySlot,
    MoneyReadPlan, NoticePlan, NoticeSlot, ReaderSlot, RequestPlan, SettlementPlan,
    SettlementTables,
};
use millrace_model_ir::AdvanceGuardIr;
use millrace_symbols::ObservationSource;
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
    let mut claims: Box<[_]> = ledger
        .claims
        .iter()
        .enumerate()
        .map(|(index, (&id, c))| {
            if let Some(n) = c.notice {
                notices.push(NoticePlan::new(
                    ClaimSlot::new(index).expect("validated claim count"),
                    n.occurrence,
                    n.delivery,
                    checked.notice_recipient(n.inbox).expect("validated route"),
                    n.inbox,
                    n.available,
                ));
            }
            ClaimPlan {
                id,
                payer: account(c.payer),
                payee: account(c.payee),
                amount_minor: c.amount_minor,
                priority: c.priority,
                notice: None,
            }
        })
        .collect();
    notices.sort_unstable_by_key(NoticePlan::order_key);
    for (index, notice) in notices.iter().enumerate() {
        claims[notice.claim.index()].notice =
            Some(NoticeSlot::new(index).expect("validated notice count"));
    }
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
    let money = |source| match source {
        ObservationSource::DeliveredMoney => MoneyReadPlan::DeliveredMoney,
        ObservationSource::PreBalance(id) => MoneyReadPlan::PreBalance(account(id)),
        ObservationSource::External | ObservationSource::Intervention => {
            unreachable!("checked guard read")
        }
    };
    let advances = checked
        .advances()
        .iter()
        .map(|&(debt, index)| {
            let rule = ledger.advances[&debt];
            let guard = match rule.guard {
                AdvanceGuardIr::Notice { claim, disclosed } => {
                    let i = claims
                        .binary_search_by_key(&claim, |c| c.id)
                        .expect("validated guard claim");
                    AdvanceGuardPlan::Notice {
                        route: claims[i].notice.expect("validated route"),
                        disclosed,
                    }
                }
                AdvanceGuardIr::Greater { left, right } => AdvanceGuardPlan::Greater {
                    left: money(left),
                    right: money(right),
                },
            };
            AdvancePlan {
                debt,
                lender: account(rule.lender),
                borrower: account(rule.borrower),
                offer: DeliverySlot::new(index).expect("validated offer"),
                guard,
                request: rule.request,
                delivery: rule.delivery,
                inbox: rule.inbox,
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
    .and_then(|plan| plan.with_advances(advances))
    .expect("validated ledger layout and payment order")
}
