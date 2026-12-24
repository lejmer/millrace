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
    let opening = bind(&plan, &ir);
    let context = ReplayContext::new(REV, &opening, None).unwrap();
    let mut history = context.start(1, 0).unwrap();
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
        history.stage_next(5).unwrap().unwrap().commit().unwrap();
        let recovered = context.restore(&history.checkpoint(), 0).unwrap();
        check_frontier(&ir, recovered.settlement(), &paid, last);
        assert_eq!(cash(recovered.settlement()), cash(&run));
    }
    check_frontier(&ir, &run, &paid, last);
    assert_eq!(
        paid,
        BTreeMap::from([(C7, DeliveryId(3)), (C8, DeliveryId(2))])
    );
    assert_eq!(cash(&run), [0, 11_000, 0]);
    assert_eq!((run.sequence(), run.pending()), (5, 0));
}

use super::{CHECKER, FUND, mixed_due_model};
use millrace::{
    CheckpointError, Difference, OpeningBalances, ReplayContext, ReplayRevision, SettlementPlan,
};

const REV: ReplayRevision = ReplayRevision {
    model: 1,
    calendar: 2,
    data: 3,
};

fn bind<'p>(plan: &'p SettlementPlan, ir: &ModelIr) -> OpeningBalances<'p> {
    let ledger = ir.ledger.as_ref().unwrap();
    OpeningBalances::bind(plan, ledger.currency, ledger.openings()).unwrap()
}

#[test]
fn restored_mixed_batch_preserves_privileged_and_recipient_order() {
    let ir = mixed_due_model();
    let plan = compile_settlement(&ir).unwrap();
    let opening = bind(&plan, &ir);
    let context = ReplayContext::new(REV, &opening, None).unwrap();
    let mut run = context.start(1, 0).unwrap();
    for _ in 0..5 {
        run.stage_next(5).unwrap().unwrap().commit().unwrap();
    }
    let snapshot = run.checkpoint();
    let mut recovered = context.restore(&snapshot, 0).unwrap();
    let batch = recovered.settlement().latest().unwrap();
    let policy = recovered.settlement().recipient(POLICY);
    assert_eq!(policy.balance(FUND), None);
    assert_eq!(policy.inbox(NOTICE).len(), 2);
    assert!(policy.inbox(REQUEST).is_empty());
    assert_eq!(
        recovered.settlement().recipient(CHECKER).balance(FUND),
        Some(5)
    );
    assert_eq!(batch.external_deliveries()[0].id, DeliveryId(5));
    assert_eq!(
        batch
            .inbox(POLICY, NOTICE)
            .map(|d| d.id.0)
            .collect::<Vec<_>>(),
        [100, 300]
    );
    assert!(batch.inbox(CHECKER, NOTICE).is_empty());
    assert_eq!(
        batch
            .delivered_notices()
            .map(|d| d.id.0)
            .collect::<Vec<_>>(),
        [100, 300, 400]
    );
    assert_eq!(
        recovered.settlement().next_instant(),
        Some(LogicalInstant {
            second: 5,
            batch: 1
        })
    );
    for r in [&mut run, &mut recovered] {
        while let Some(batch) = r.stage_next(9).unwrap() {
            batch.commit().unwrap();
        }
        assert_eq!(r.checkpoint().manifest().external_batches, 5);
        assert_eq!(r.settlement().sequence(), 7);
    }
    assert_eq!(run.first_divergence(&recovered).unwrap(), None);
    let changed = ReplayRevision { calendar: 4, ..REV };
    assert!(matches!(
        ReplayContext::new(changed, &opening, None)
            .unwrap()
            .restore(&snapshot, 0),
        Err(CheckpointError::Incompatible("authored revisions"))
    ));
    let ledger = ir.ledger.as_ref().unwrap();
    let other = OpeningBalances::bind(
        &plan,
        ledger.currency,
        ledger.openings().map(|(id, n)| (id, n + 1)),
    )
    .unwrap();
    assert!(matches!(
        ReplayContext::new(REV, &other, None)
            .unwrap()
            .restore(&snapshot, 0),
        Err(CheckpointError::Incompatible("initial data or capacity"))
    ));
}

#[test]
fn priority_intervention_reports_first_changed_use_after_common_prefix() {
    let build = |priority| {
        model(
            [9_000, 0, 1_000],
            &[
                (ClaimId(6), claim(THIRD, BUYER, 1_000, None)),
                (C7, claim(BUYER, FUND, 7_000, Some(priority))),
                (C8, claim(BUYER, THIRD, 5_000, Some(1 - priority))),
            ],
            &[(9, ClaimId(6), 0), (11, C7, 1), (12, C8, 1)],
        )
    };
    let a = build(0);
    let b = build(1);
    let pa = compile_settlement(&a).unwrap();
    let pb = compile_settlement(&b).unwrap();
    let oa = bind(&pa, &a);
    let ob = bind(&pb, &b);
    let ca = ReplayContext::new(REV, &oa, None).unwrap();
    let cb = ReplayContext::new(REV, &ob, None).unwrap();
    let mut left = ca.start(1, 0).unwrap();
    let mut right = cb.start(2, 0).unwrap();
    left.stage_next(0).unwrap().unwrap().commit().unwrap();
    right.stage_next(0).unwrap().unwrap().commit().unwrap();
    assert_eq!(left.first_divergence(&right).unwrap(), None);
    assert!(cb.restore(&left.checkpoint(), 0).is_err());
    left.stage_next(1).unwrap().unwrap().commit().unwrap();
    assert!(matches!(
        left.first_divergence(&right).unwrap().unwrap().difference,
        Difference::End { left_ended: false }
    ));
    right.stage_next(1).unwrap().unwrap().commit().unwrap();
    let report = left.first_divergence(&right).unwrap().unwrap();
    assert_eq!(
        (report.commit, report.left_at, report.right_at),
        (2, Some(at(1)), Some(at(1)))
    );
    let Difference::Payment(Some(l), Some(r)) = report.difference else {
        panic!("expected payment")
    };
    assert_eq!(
        (l.outcome.claim, l.outcome.delivery, l.outcome.occurrence),
        (C7, DeliveryId(11), OccurrenceId(11))
    );
    assert_eq!((r.outcome.claim, r.outcome.delivery), (C8, DeliveryId(12)));
    assert_eq!((l.priority, r.priority), (Some(0), Some(0)));
    assert_eq!((l.opening_cash, r.opening_cash), (10_000, 10_000));
    assert_eq!((l.payer_after, r.payer_after), (3_000, 5_000));
}

#[test]
fn missing_first_route_cannot_shift_the_next_paid_use() {
    let build = |first| {
        let mut a = claim(BUYER, FUND, 1000, Some(0));
        a.notice = first;
        let mut b = claim(BUYER, THIRD, 1000, Some(1));
        b.notice = Some(notice(101, 5));
        model([2000, 0, 0], &[(C7, a), (C8, b)], &[(1, C7, 0), (2, C8, 0)])
    };
    let a = build(Some(notice(100, 4)));
    let b = build(None);
    let pa = compile_settlement(&a).unwrap();
    let pb = compile_settlement(&b).unwrap();
    let oa = bind(&pa, &a);
    let ob = bind(&pb, &b);
    let mut left = ReplayContext::new(REV, &oa, None)
        .unwrap()
        .start(1, 0)
        .unwrap();
    let mut right = ReplayContext::new(REV, &ob, None)
        .unwrap()
        .start(2, 0)
        .unwrap();
    for run in [&mut left, &mut right] {
        run.stage_next(0).unwrap().unwrap().commit().unwrap();
    }
    let change = left.first_divergence(&right).unwrap().unwrap();
    let Difference::NoticeIssued(Some(issued), None) = change.difference else {
        panic!("missing C7 route")
    };
    assert_eq!(issued.id, DeliveryId(100));
    assert_eq!(issued.payload, millrace::EventPayload::Claim(C7));
    assert_eq!(
        left.first_inbox_divergence(&right, POLICY, NOTICE).unwrap(),
        None
    );
}
