use millrace::{
    AccountId, AccountIr, ClaimId, ClaimIr, Currency, DeliveryId, DeliveryIr, EventPayload,
    EventType, InboxId, InboxIr, InboxPolicy, InstanceId, LedgerError, LedgerIr, LogicalInstant,
    ModelBuilder, ModelIr, NoticeIr, OccurrenceId, OccurrenceIr, PostingError, SettlementRun,
    SettlementStatus, compile_settlement, lower_to_settlement_plan, validate_settlement,
};

const LEDGER: InstanceId = InstanceId(1);
const SCHEDULER: InstanceId = InstanceId(2);
const POLICY: InstanceId = InstanceId(3);
const CHECKER: InstanceId = InstanceId(4);
const REQUEST: InboxId = InboxId(1);
const NOTICE: InboxId = InboxId(2);
const BUYER: AccountId = AccountId(0);
const FUND: AccountId = AccountId(31);
const THIRD: AccountId = AccountId(u64::MAX);
const C7: ClaimId = ClaimId(7);
const C8: ClaimId = ClaimId(8);

fn at(second: u64) -> LogicalInstant {
    LogicalInstant { second, batch: 0 }
}

fn claim(payer: AccountId, payee: AccountId, amount_minor: i64, priority: Option<u32>) -> ClaimIr {
    ClaimIr {
        payer,
        payee,
        amount_minor,
        priority,
        notice: None,
    }
}

fn notice(id: u64, second: u64) -> NoticeIr {
    NoticeIr {
        occurrence: OccurrenceId(id),
        delivery: DeliveryId(id),
        inbox: NOTICE,
        available: at(second),
    }
}

fn model(
    openings: [i64; 3],
    claims: &[(ClaimId, ClaimIr)],
    requests: &[(u64, ClaimId, u64)],
) -> ModelIr {
    let mut m = ModelBuilder::new();
    for (id, recipient, source) in [(REQUEST, LEDGER, SCHEDULER), (NOTICE, POLICY, LEDGER)] {
        m.declare_inbox(
            id,
            InboxIr {
                recipient,
                sources: [source].into(),
                payload: EventType::Claim,
                policy: InboxPolicy::Collect,
            },
        )
        .unwrap();
    }
    let mut ledger = LedgerIr::new(Currency::SEK, REQUEST);
    for (id, opening_minor) in [BUYER, FUND, THIRD].into_iter().zip(openings) {
        ledger.accounts.insert(
            id,
            AccountIr {
                opening_minor,
                reader: (id == FUND).then_some(CHECKER),
            },
        );
    }
    ledger.claims.extend(claims.iter().copied());
    m.declare_ledger(ledger).unwrap();
    assert!(
        m.declare_ledger(LedgerIr::new(Currency::EUR, REQUEST))
            .is_err()
    );
    for &(id, c, second) in requests {
        let occurrence = OccurrenceId(id);
        m.declare_occurrence(
            occurrence,
            OccurrenceIr {
                source: SCHEDULER,
                at: at(second),
                payload: EventPayload::Claim(c),
            },
        )
        .unwrap();
        m.declare_delivery(
            DeliveryId(id),
            DeliveryIr {
                occurrence,
                inbox: REQUEST,
                available: at(second),
                rank: None,
            },
        )
        .unwrap();
    }
    m.into_ir()
}

fn c7() -> ClaimIr {
    ClaimIr {
        notice: Some(notice(100, 5)),
        ..claim(BUYER, FUND, 5_000, None)
    }
}

fn cash(run: &SettlementRun<'_>) -> [i64; 3] {
    [BUYER, FUND, THIRD].map(|id| run.balance(LEDGER, id).unwrap())
}

#[test]
fn abort_then_retry_discharges_once_and_publishes_one_authorised_notice() {
    let mut ir = model(
        [8_000, 6_000, 0],
        &[(C7, c7())],
        &[(9, C7, 1), (3, C7, 2), (4, C7, 6)],
    );
    let copy = ir.schedule.deliveries[&DeliveryId(9)];
    ir.schedule.deliveries.insert(DeliveryId(8), copy);
    let plan = compile_settlement(&ir).unwrap();
    assert_eq!(
        plan,
        lower_to_settlement_plan(&validate_settlement(&ir).unwrap())
    );
    let mut run = SettlementRun::new(&plan);
    assert!(run.stage_next(0).unwrap().is_none());
    {
        let attempt = run.stage_next(1).unwrap().unwrap();
        assert_eq!(attempt.instant(), at(1));
        assert_eq!(attempt.inbox(LEDGER, REQUEST).len(), 2);
        assert!(attempt.inbox(POLICY, NOTICE).is_empty());
        assert_eq!(attempt.balance(CHECKER, FUND), Some(6_000));
        assert_eq!(attempt.balance(CHECKER, BUYER), None);
        assert_eq!(attempt.balance(POLICY, FUND), None);
    }
    assert!(run.latest().is_none());
    assert_eq!(
        (run.sequence(), run.pending(), run.next_instant()),
        (0, 4, Some(at(1)))
    );
    assert_eq!(cash(&run), [8_000, 6_000, 0]);
    assert_eq!(run.outstanding(C7), Some(5_000));
    let paid = run.stage_next(1).unwrap().unwrap().commit();
    assert_eq!(paid.accounts_touched(), 2);
    let [first, second] = paid.outcomes() else {
        panic!("expected both uses")
    };
    assert_eq!(first.delivery, DeliveryId(8));
    assert_eq!(first.occurrence, second.occurrence);
    assert_eq!(
        (first.status, second.status),
        (SettlementStatus::Paid, SettlementStatus::DuplicateRequest)
    );
    assert!(paid.inbox(POLICY, NOTICE).is_empty());
    assert_eq!(run.settled_at(C7), Some(at(1)));
    assert_eq!(run.outstanding(C7), Some(0));
    assert_eq!(cash(&run), [3_000, 11_000, 0]);
    assert_eq!(run.pending(), 3);
    let repeat = run.stage_next(2).unwrap().unwrap().commit();
    assert_eq!(
        repeat.outcomes()[0].status,
        SettlementStatus::AlreadySettled
    );
    assert!(run.stage_next(4).unwrap().is_none());
    for _ in 0..2 {
        assert_eq!((run.sequence(), run.pending()), (2, 2));
        let attempt = run.stage_next(5).unwrap().unwrap();
        assert!(attempt.inbox(CHECKER, NOTICE).is_empty());
        assert_eq!(attempt.inbox(POLICY, NOTICE).len(), 1);
    }
    let batch = run.stage_next(5).unwrap().unwrap().commit();
    let d = batch.inbox(POLICY, NOTICE)[0];
    assert_eq!(
        (d.source, d.payload, d.occurred, d.available),
        (LEDGER, EventPayload::Claim(C7), at(1), at(5))
    );
    assert_eq!((d.id, d.occurrence), (DeliveryId(100), OccurrenceId(100)));
    assert_eq!(
        run.stage_next(6).unwrap().unwrap().commit().outcomes()[0].status,
        SettlementStatus::AlreadySettled
    );
    assert_eq!((run.pending(), run.sequence()), (0, 4));
    assert_eq!(cash(&run), [3_000, 11_000, 0]);
    assert_eq!(cash(&SettlementRun::new(&plan)), [8_000, 6_000, 0]);
}

#[test]
fn insufficient_cash_commits_a_refusal_without_discharge_or_notification() {
    let ir = model([4_999, 6_000, 0], &[(C7, c7())], &[(1, C7, 1), (2, C7, 1)]);
    let plan = compile_settlement(&ir).unwrap();
    let mut run = SettlementRun::new(&plan);
    let batch = run.stage_next(1).unwrap().unwrap().commit();
    assert_eq!(batch.accounts_touched(), 0);
    assert_eq!(
        batch.outcomes()[0].status,
        SettlementStatus::InsufficientFunds
    );
    assert_eq!(
        batch.outcomes()[1].status,
        SettlementStatus::DuplicateRequest
    );
    assert_eq!(cash(&run), [4_999, 6_000, 0]);
    assert_eq!(
        (run.outstanding(C7), run.settled_at(C7)),
        (Some(5_000), None)
    );
    assert_eq!((run.sequence(), run.pending()), (1, 0));
    assert!(run.stage_next(u64::MAX).unwrap().is_none());
}

#[test]
fn competing_withdrawals_require_unique_priorities_and_ignore_insertion_and_id_order() {
    let build = |a, b, requests: &[_]| {
        model(
            [10_000, 0, 0],
            &[
                (C7, claim(BUYER, FUND, 7_000, a)),
                (C8, claim(BUYER, THIRD, 5_000, b)),
            ],
            requests,
        )
    };
    let requests = [(1, C7, 1), (2, C8, 1)];
    for (a, b) in [
        (None, None),
        (None, Some(0)),
        (Some(3), None),
        (Some(1), Some(1)),
    ] {
        assert!(matches!(
            compile_settlement(&build(a, b, &requests)),
            Err(LedgerError::AmbiguousPriority { payer: BUYER, .. })
        ));
    }
    for (a, b, expected, winner, loser, amount) in [
        (0, 1, [3_000, 7_000, 0], C7, C8, 5_000),
        (1, 0, [5_000, 0, 5_000], C8, C7, 7_000),
    ] {
        let plan = compile_settlement(&build(Some(a), Some(b), &requests)).unwrap();
        assert_eq!(
            plan,
            compile_settlement(&build(Some(a), Some(b), &[requests[1], requests[0]])).unwrap()
        );
        let mut run = SettlementRun::new(&plan);
        let batch = run.stage_next(1).unwrap().unwrap().commit();
        assert_eq!(batch.outcomes()[0].claim, winner);
        assert_eq!(
            batch.outcomes()[1].status,
            SettlementStatus::InsufficientFunds
        );
        assert_eq!(cash(&run), expected);
        assert_eq!(
            (run.outstanding(winner), run.outstanding(loser)),
            (Some(0), Some(amount))
        );
    }
}

#[test]
fn credits_add_but_cannot_fund_another_payment_until_the_next_batch() {
    let c9 = ClaimId(9);
    let mut ir = model(
        [5_000, 0, 7_000],
        &[
            (C7, c7()),
            (
                C8,
                ClaimIr {
                    notice: Some(notice(99, 5)),
                    ..claim(THIRD, FUND, 7_000, None)
                },
            ),
            (c9, claim(FUND, BUYER, 12_000, None)),
        ],
        &[(1, C7, 1), (2, C8, 1), (3, c9, 1), (4, c9, 1), (5, C7, 5)],
    );
    ir.schedule
        .deliveries
        .get_mut(&DeliveryId(4))
        .unwrap()
        .available
        .batch = 1;
    let plan = compile_settlement(&ir).unwrap();
    let mut run = SettlementRun::new(&plan);
    assert_eq!(
        run.stage_next(1)
            .unwrap()
            .unwrap()
            .commit()
            .accounts_touched(),
        3
    );
    assert_eq!(cash(&run), [0, 12_000, 0]);
    assert_eq!(run.outstanding(c9), Some(12_000));
    run.stage_next(1).unwrap().unwrap().commit();
    assert_eq!(cash(&run), [12_000, 0, 0]);
    assert_eq!(run.outstanding(c9), Some(0));
    assert_eq!(run.pending(), 3);
    let batch = run.stage_next(5).unwrap().unwrap().commit();
    assert_eq!(batch.sequence(), 3);
    assert_eq!(batch.inbox(LEDGER, REQUEST).len(), 1);
    let notices = batch.inbox(POLICY, NOTICE);
    assert_eq!(notices.len(), 2);
    assert_eq!(
        (notices[0].id, notices[1].id),
        (DeliveryId(99), DeliveryId(100))
    );
    assert_eq!(run.pending(), 0);
}

#[test]
fn overflow_after_staging_leaves_the_previous_commit_and_due_work_intact() {
    let c9 = ClaimId(9);
    let ir = model(
        [8_000, 6_000, i64::MAX],
        &[
            (C7, c7()),
            (C8, claim(BUYER, FUND, 100, None)),
            (c9, claim(FUND, THIRD, 1, None)),
        ],
        &[(1, C7, 1), (2, C8, 5), (3, c9, 5)],
    );
    let plan = compile_settlement(&ir).unwrap();
    let mut run = SettlementRun::new(&plan);
    let paid = run.stage_next(1).unwrap().unwrap().commit().outcomes()[0];
    for _ in 0..2 {
        assert!(matches!(
            run.stage_next(5),
            Err(PostingError::BalanceOverflow(THIRD))
        ));
        assert_eq!(cash(&run), [3_000, 11_000, i64::MAX]);
        assert_eq!(
            (run.outstanding(C8), run.outstanding(c9)),
            (Some(100), Some(1))
        );
        assert_eq!(
            (run.pending(), run.sequence(), run.next_instant()),
            (3, 1, Some(at(5)))
        );
        assert_eq!(run.latest().unwrap().outcomes(), [paid]);
    }
}

#[test]
fn only_the_final_balance_must_fit_the_minor_unit_type() {
    let ir = model(
        [5_000, i64::MAX, 0],
        &[(C7, c7()), (C8, claim(FUND, THIRD, 5_000, None))],
        &[(1, C7, 1), (2, C8, 1)],
    );
    let plan = compile_settlement(&ir).unwrap();
    let mut run = SettlementRun::new(&plan);
    run.stage_next(1).unwrap().unwrap().commit();
    assert_eq!(cash(&run), [0, i64::MAX, 5_000]);
}

#[test]
fn notice_time_is_checked_when_a_payment_would_actually_issue_it() {
    let ir = model([8_000, 6_000, 0], &[(C7, c7())], &[(1, C7, 5)]);
    let plan = compile_settlement(&ir).unwrap();
    let mut run = SettlementRun::new(&plan);
    assert!(matches!(
        run.stage_next(5),
        Err(PostingError::InvalidNoticeTime { claim: C7, .. })
    ));
    assert_eq!(
        (run.pending(), run.sequence(), run.outstanding(C7)),
        (1, 0, Some(5_000))
    );
    assert_eq!(cash(&run), [8_000, 6_000, 0]);
}

#[test]
fn malformed_claims_and_forged_notices_are_rejected_before_lowering() {
    let check = |c| compile_settlement(&model([1, 1, 1], &[(C7, c)], &[(1, C7, 1)])).unwrap_err();
    assert_eq!(
        check(claim(BUYER, FUND, 0, None)),
        LedgerError::InvalidAmount(C7)
    );
    assert_eq!(
        check(claim(FUND, FUND, 5, None)),
        LedgerError::SameAccount(C7)
    );
    assert!(matches!(
        check(claim(AccountId(12), FUND, 5, None)),
        LedgerError::UnknownAccount { .. }
    ));
    assert_eq!(
        check(ClaimIr {
            notice: Some(notice(1, 5)),
            ..c7()
        }),
        LedgerError::DuplicateOccurrence(OccurrenceId(1))
    );
    let mut ir = model([1, 1, 1], &[(C7, c7())], &[(1, C7, 1)]);
    let error = |ir: &ModelIr| compile_settlement(ir).unwrap_err();
    ir.schedule
        .inboxes
        .get_mut(&NOTICE)
        .unwrap()
        .sources
        .clear();
    assert!(matches!(error(&ir), LedgerError::InvalidNoticeInbox { .. }));
    ir.schedule
        .inboxes
        .get_mut(&NOTICE)
        .unwrap()
        .sources
        .insert(LEDGER);
    ir.schedule
        .occurrences
        .get_mut(&OccurrenceId(1))
        .unwrap()
        .source = LEDGER;
    ir.schedule
        .deliveries
        .get_mut(&DeliveryId(1))
        .unwrap()
        .inbox = NOTICE;
    assert_eq!(
        error(&ir),
        LedgerError::ExternalNotice {
            delivery: DeliveryId(1),
            inbox: NOTICE
        }
    );
    assert!(matches!(
        error(&model([1, 1, 1], &[], &[(1, C7, 1)])),
        LedgerError::UnknownClaim { .. }
    ));
    assert_eq!(
        error(&model([-1, 1, 1], &[], &[])),
        LedgerError::NegativeOpening(BUYER)
    );
}

#[test]
fn structural_boundary_rejects_reordered_or_unrelated_requests() {
    let model = model([8_000, 6_000, 0], &[(C7, c7())], &[(1, C7, 1), (2, C7, 2)]);
    let plan = compile_settlement(&model).unwrap();
    let rebuild = |requests: Vec<_>| {
        millrace::SettlementPlan::from_parts(
            millrace::compile_schedule(&model).unwrap(),
            plan.currency(),
            plan.owner(),
            REQUEST,
            plan.accounts().into(),
            plan.claims().into(),
            requests.into_boxed_slice(),
        )
    };
    let mut requests = plan.requests().to_vec();
    requests.reverse();
    assert!(rebuild(requests).is_none());
    let mut requests = plan.requests().to_vec();
    requests[1].occurrence = OccurrenceId(1);
    assert!(rebuild(requests).is_none());
    assert!(rebuild(vec![]).is_none());
}
