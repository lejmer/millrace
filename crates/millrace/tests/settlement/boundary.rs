//! Reconstruct pending work from semantic IDs and the committed boundary.
//! This intentionally scans the small fixture independently of runtime indexes.
use std::collections::BTreeMap;

use millrace::{
    ClaimId, DeliveryId, DeliveryIr, LogicalInstant, ModelIr, OccurrenceId, SettlementRun,
    SettlementStatus, compile_settlement,
};

use super::{
    BUYER, C7, C8, NOTICE, POLICY, REQUEST, THIRD, at, c7, cash, claim, model, notice, start,
};

fn check_frontier(
    ir: &ModelIr,
    run: &SettlementRun<'_>,
    paid: &BTreeMap<ClaimId, DeliveryId>,
    last: Option<LogicalInstant>,
) {
    let ledger = ir.ledger.as_ref().unwrap();
    let mut pending = Vec::new();
    for delivery in ir.schedule.deliveries.values() {
        if Some(delivery.available) > last {
            pending.push(delivery.available);
        }
    }
    let mut latest = Vec::new();
    for (&id, claim) in &ledger.claims {
        let settled = paid.get(&id).map(|d| ir.schedule.deliveries[d].available);
        assert_eq!(run.settled_at(id), settled);
        let (Some(occurred), Some(route)) = (settled, claim.notice) else {
            continue;
        };
        if Some(route.available) > last {
            pending.push(route.available);
        } else if Some(route.available) == last {
            latest.push((route.delivery, occurred));
        }
    }
    latest.sort_unstable();
    assert_eq!(run.pending(), pending.len());
    assert_eq!(run.next_instant(), pending.into_iter().min());
    assert_eq!(run.latest().map(|b| b.instant()), last);
    if let Some(batch) = run.latest() {
        let visible = batch.inbox(POLICY, NOTICE).map(|d| (d.id, d.occurred));
        assert!(visible.eq(latest));
    }
}

#[test]
fn successful_delivery_and_closed_batch_reconstruct_pending_notices() {
    // Refuse C7, fund its payer, then accept the same occurrence via a
    // different delivery. The two notices share a second but not a batch.
    let later = LogicalInstant {
        second: 5,
        batch: 1,
    };
    let credit = millrace::ClaimIr {
        notice: Some(millrace::NoticeIr {
            available: later,
            ..notice(101, 5)
        }),
        ..claim(THIRD, BUYER, 5_000, None)
    };
    let mut ir = model(
        [0, 6_000, 5_000],
        &[(C7, c7()), (C8, credit)],
        &[(1, C7, 1), (2, C8, 2)],
    );
    let retry = LogicalInstant {
        second: 2,
        batch: 1,
    };
    ir.schedule.deliveries.insert(
        DeliveryId(3),
        DeliveryIr {
            occurrence: OccurrenceId(1),
            inbox: REQUEST,
            available: retry,
            rank: None,
        },
    );
    let plan = compile_settlement(&ir).unwrap();
    let mut run = start(&plan, &ir);
    let mut paid = BTreeMap::new();
    let mut last = None;
    for instant in [at(1), at(2), retry, at(5), later] {
        check_frontier(&ir, &run, &paid, last);
        let before = cash(&run);
        let attempt = run.stage_next(5).unwrap().unwrap();
        assert_eq!(attempt.instant(), instant);
        let _ = std::mem::ManuallyDrop::new(attempt);
        check_frontier(&ir, &run, &paid, last);
        assert_eq!(cash(&run), before);

        let batch = run.stage_next(5).unwrap().unwrap().commit();
        assert_eq!(batch.instant(), instant);
        for outcome in batch.outcomes() {
            if outcome.status == SettlementStatus::Paid {
                assert!(paid.insert(outcome.claim, outcome.delivery).is_none());
            }
        }
        last = Some(instant);
    }
    check_frontier(&ir, &run, &paid, last);
    assert_eq!(
        paid,
        BTreeMap::from([(C7, DeliveryId(3)), (C8, DeliveryId(2))])
    );
    assert_eq!(cash(&run), [0, 11_000, 0]);
    assert_eq!((run.sequence(), run.pending()), (5, 0));
}
