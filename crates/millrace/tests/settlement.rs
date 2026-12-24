use millrace::{
    AccountId, AccountIr, ClaimId, ClaimIr, Currency, DeliveryId, DeliveryIr, EventPayload,
    EventType, InboxId, InboxIr, InboxPolicy, InstanceId, LedgerError, LedgerIr, LogicalInstant,
    ModelBuilder, ModelIr, NoticeIr, OccurrenceId, OccurrenceIr, OpeningBalances, OpeningError,
    PostingError, SettlementPlan, SettlementRun, SettlementStatus, SettlementTables,
    compile_settlement, lower_to_settlement_plan, validate_settlement,
};

#[path = "settlement/boundary.rs"]
mod boundary;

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

fn start<'p>(plan: &'p SettlementPlan, model: &ModelIr) -> SettlementRun<'p> {
    let ledger = model.ledger.as_ref().unwrap();
    let opening = OpeningBalances::bind(plan, ledger.currency, ledger.openings()).unwrap();
    SettlementRun::new(&opening)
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
    let mut run = start(&plan, &ir);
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
    let (first, second) = {
        let mut outcomes = paid.outcomes();
        assert_eq!(outcomes.len(), 2);
        let first = outcomes.next().unwrap();
        let second = outcomes.next().unwrap();
        (first, second)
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
        repeat.outcomes().next().unwrap().status,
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
    let d = batch.inbox(POLICY, NOTICE).next().unwrap();
    assert_eq!(
        (d.source, d.payload, d.occurred, d.available),
        (LEDGER, EventPayload::Claim(C7), at(1), at(5))
    );
    assert_eq!((d.id, d.occurrence), (DeliveryId(100), OccurrenceId(100)));
    assert_eq!(
        run.stage_next(6)
            .unwrap()
            .unwrap()
            .commit()
            .outcomes()
            .next()
            .unwrap()
            .status,
        SettlementStatus::AlreadySettled
    );
    assert_eq!((run.pending(), run.sequence()), (0, 4));
    assert_eq!(cash(&run), [3_000, 11_000, 0]);
    assert_eq!(cash(&start(&plan, &ir)), [8_000, 6_000, 0]);
}

#[test]
fn insufficient_cash_commits_a_refusal_without_discharge_or_notification() {
    let ir = model([4_999, 6_000, 0], &[(C7, c7())], &[(1, C7, 1), (2, C7, 1)]);
    let plan = compile_settlement(&ir).unwrap();
    let mut run = start(&plan, &ir);
    let batch = run.stage_next(1).unwrap().unwrap().commit();
    assert_eq!(batch.accounts_touched(), 0);
    assert_eq!(
        batch.outcomes().next().unwrap().status,
        SettlementStatus::InsufficientFunds
    );
    assert_eq!(
        batch.outcomes().nth(1).unwrap().status,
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
        let ir = build(Some(a), Some(b), &requests);
        let plan = compile_settlement(&ir).unwrap();
        assert_eq!(
            plan,
            compile_settlement(&build(Some(a), Some(b), &[requests[1], requests[0]])).unwrap()
        );
        let mut run = start(&plan, &ir);
        let batch = run.stage_next(1).unwrap().unwrap().commit();
        assert_eq!(batch.outcomes().next().unwrap().claim, winner);
        assert_eq!(
            batch.outcomes().nth(1).unwrap().status,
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
    let mut run = start(&plan, &ir);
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
    let notices: Vec<_> = batch.inbox(POLICY, NOTICE).collect();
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
    let mut run = start(&plan, &ir);
    let paid = run
        .stage_next(1)
        .unwrap()
        .unwrap()
        .commit()
        .outcomes()
        .next()
        .unwrap();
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
        assert!(run.latest().unwrap().outcomes().eq([paid]));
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
    let mut run = start(&plan, &ir);
    run.stage_next(1).unwrap().unwrap().commit();
    assert_eq!(cash(&run), [0, i64::MAX, 5_000]);
}

#[test]
fn notice_time_is_checked_when_a_payment_would_actually_issue_it() {
    let ir = model([8_000, 6_000, 0], &[(C7, c7())], &[(1, C7, 5)]);
    let plan = compile_settlement(&ir).unwrap();
    let mut run = start(&plan, &ir);
    assert!(matches!(
        run.stage_next(5),
        Err(PostingError::InvalidNoticeTime { claim: C7, .. })
    ));
    assert_eq!(
        (run.pending(), run.sequence(), run.outstanding(C7)),
        (1, 0, Some(5_000))
    );
    assert_eq!(cash(&run), [8_000, 6_000, 0]);

    // The same instant is invalid for issuance, but a refusal issues nothing.
    let refused = model([0, 0, 0], &[(C7, c7())], &[(1, C7, 5)]);
    let mut run = start(&plan, &refused);
    let batch = run.stage_next(5).unwrap().unwrap().commit();
    assert_eq!(
        batch.outcomes().next().unwrap().status,
        SettlementStatus::InsufficientFunds
    );
    assert_eq!(run.pending(), 0);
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
            SettlementTables {
                accounts: plan.accounts().into(),
                readers: plan.tables().readers.clone(),
                claims: plan.claims().into(),
                notices: plan.tables().notices.clone(),
                requests: requests.into_boxed_slice(),
            },
        )
    };
    let mut requests = plan.requests().to_vec();
    requests.reverse();
    assert!(rebuild(requests).is_none());
    let mut requests = plan.requests().to_vec();
    requests[1].delivery = requests[0].delivery;
    assert!(rebuild(requests).is_none());
    assert!(rebuild(vec![]).is_none());
}

#[test]
fn shared_plan_accepts_distinct_openings_and_preserves_run_isolation() {
    let ir = model([8_000, 6_000, 0], &[(C7, c7())], &[(1, C7, 1)]);
    let plan = compile_settlement(&ir).unwrap();
    let poor = model([4_999, 6_000, 0], &[(C7, c7())], &[(1, C7, 1)]);
    assert_eq!(plan, compile_settlement(&poor).unwrap());
    let defaults = ir.ledger.as_ref().unwrap();
    let rich = OpeningBalances::bind(&plan, defaults.currency, defaults.openings()).unwrap();
    let alternative = OpeningBalances::bind(
        &plan,
        Currency::SEK,
        [(BUYER, 4_999), (FUND, 6_000), (THIRD, 0)],
    )
    .unwrap();
    assert!(std::ptr::eq(rich.plan(), alternative.plan()));
    assert_eq!(alternative.allocated_bytes(), 3 * size_of::<i64>());
    let mut paid = SettlementRun::new(&rich);
    let mut refused = SettlementRun::new(&alternative);
    paid.stage_next(1).unwrap().unwrap().commit();
    assert_eq!(cash(&refused), [4_999, 6_000, 0]);
    refused.stage_next(1).unwrap().unwrap().commit();
    assert_eq!(cash(&paid), [3_000, 11_000, 0]);
    assert_eq!((paid.outstanding(C7), paid.pending()), (Some(0), 1));
    assert_eq!(
        (refused.outstanding(C7), refused.pending()),
        (Some(5_000), 0)
    );
    assert_eq!(cash(&SettlementRun::new(&rich)), [8_000, 6_000, 0]);
}

#[test]
fn opening_binding_checks_currency_domain_and_exact_identity_order() {
    let ir = model([0, 0, 0], &[], &[]);
    let plan = compile_settlement(&ir).unwrap();
    let invalid = |rows: &[(AccountId, i64)]| {
        OpeningBalances::bind(&plan, Currency::SEK, rows.iter().copied()).unwrap_err()
    };
    assert_eq!(
        OpeningBalances::bind(&plan, Currency::EUR, []).unwrap_err(),
        OpeningError::Currency {
            expected: Currency::SEK,
            actual: Currency::EUR
        }
    );
    assert_eq!(
        invalid(&[(BUYER, 1), (FUND, 2)]),
        OpeningError::Missing(THIRD)
    );
    assert_eq!(
        invalid(&[(BUYER, 1), (BUYER, 2), (THIRD, 3)]),
        OpeningError::Unexpected {
            expected: FUND,
            actual: BUYER
        }
    );
    assert_eq!(
        invalid(&[(FUND, 1), (BUYER, 2), (THIRD, 3)]),
        OpeningError::Unexpected {
            expected: BUYER,
            actual: FUND
        }
    );
    assert_eq!(
        invalid(&[(BUYER, 1), (AccountId(2), 2), (THIRD, 3)]),
        OpeningError::Unexpected {
            expected: FUND,
            actual: AccountId(2)
        }
    );
    assert_eq!(
        invalid(&[(BUYER, 1), (FUND, 2), (THIRD, 3), (BUYER, 1)]),
        OpeningError::Extra(BUYER)
    );
    assert_eq!(
        invalid(&[(BUYER, 1), (FUND, 2), (THIRD, -1)]),
        OpeningError::Negative(THIRD)
    );
}

#[test]
fn settlement_time_is_the_successful_delivery_even_after_refusal_and_delay() {
    let mut ir = model(
        [0, 6_000, 5_000],
        &[(C7, c7()), (C8, claim(THIRD, BUYER, 5_000, None))],
        &[(1, C7, 1), (2, C8, 2)],
    );
    let delayed = DeliveryIr {
        occurrence: OccurrenceId(1),
        inbox: REQUEST,
        available: LogicalInstant {
            second: 2,
            batch: 1,
        },
        rank: None,
    };
    ir.schedule.deliveries.insert(DeliveryId(u64::MAX), delayed);
    let plan = compile_settlement(&ir).unwrap();
    let mut run = start(&plan, &ir);
    run.stage_next(1).unwrap().unwrap().commit();
    assert_eq!(run.settled_at(C7), None);
    run.stage_next(2).unwrap().unwrap().commit();
    let result = run
        .stage_next(2)
        .unwrap()
        .unwrap()
        .commit()
        .outcomes()
        .next()
        .unwrap();
    assert_eq!(
        (result.delivery, result.occurrence),
        (DeliveryId(u64::MAX), OccurrenceId(1))
    );
    assert_eq!(run.settled_at(C7), Some(delayed.available));
    let notice = run
        .stage_next(5)
        .unwrap()
        .unwrap()
        .commit()
        .inbox(POLICY, NOTICE)
        .next()
        .unwrap();
    assert_eq!(notice.occurred, delayed.available);
}

#[test]
fn bulk_notice_checks_choose_the_first_failure_in_declaration_order() {
    let notices = |pairs: &[(u64, u64)]| {
        let claims: Vec<_> = pairs
            .iter()
            .enumerate()
            .map(|(i, &(event, delivery))| {
                let route = NoticeIr {
                    delivery: DeliveryId(delivery),
                    ..notice(event, 5)
                };
                (
                    ClaimId(i as u64),
                    ClaimIr {
                        notice: Some(route),
                        ..c7()
                    },
                )
            })
            .collect();
        model([1, 1, 1], &claims, &[])
    };
    let error = |ir: &ModelIr| compile_settlement(ir).unwrap_err();
    // The highest ID collides first. An occurrence wins a same-claim tie.
    assert_eq!(
        error(&notices(&[(50, 90), (50, 90), (1, 3), (1, 3)])),
        LedgerError::DuplicateOccurrence(OccurrenceId(50))
    );
    assert_eq!(
        error(&notices(&[(50, 90), (51, 90), (50, 3), (1, 3)])),
        LedgerError::DuplicateDelivery(DeliveryId(90))
    );
    let mut ir = notices(&[(1, 1), (2, 2), (2, 3)]);
    ir.ledger
        .as_mut()
        .unwrap()
        .claims
        .get_mut(&ClaimId(1))
        .unwrap()
        .amount_minor = 0;
    assert_eq!(error(&ir), LedgerError::InvalidAmount(ClaimId(1)));
}

#[test]
fn structural_boundary_rejects_missing_routes_and_out_of_range_slots() {
    let ir = model([8_000, 6_000, 0], &[(C7, c7())], &[(1, C7, 1)]);
    let plan = compile_settlement(&ir).unwrap();
    let rebuild = |edit: fn(&mut SettlementTables)| {
        let mut tables = SettlementTables {
            accounts: plan.accounts().into(),
            claims: plan.claims().into(),
            requests: plan.requests().into(),
            readers: plan.tables().readers.clone(),
            notices: plan.tables().notices.clone(),
        };
        edit(&mut tables);
        SettlementPlan::from_parts(
            millrace::compile_schedule(&ir).unwrap(),
            plan.currency(),
            plan.owner(),
            REQUEST,
            tables,
        )
    };
    assert_eq!(rebuild(|_| {}).as_ref(), Some(&plan));
    assert!(rebuild(|t| t.readers = Box::new([])).is_none());
    assert!(rebuild(|t| t.notices = Box::new([])).is_none());
    assert!(rebuild(|t| t.notices[0].claim = millrace::ClaimSlot::new(1).unwrap()).is_none());
    assert!(rebuild(|t| t.claims[0].notice = None).is_none());
    assert!(rebuild(|t| t.claims[0].payer = millrace::AccountSlot::new(3).unwrap()).is_none());
    assert!(rebuild(|t| t.requests[0].claim = millrace::ClaimSlot::new(1).unwrap()).is_none());
    assert!(
        rebuild(|t| t.requests[0].delivery = millrace::DeliverySlot::new(1).unwrap()).is_none()
    );
}

fn mixed_due_model() -> ModelIr {
    let other = InboxId(3);
    let next = LogicalInstant {
        second: 5,
        batch: 1,
    };
    // Per row: delivery ID, destination, delivery instant. The middle
    // policy declaration never fires. Payment order differs from both
    // delivery order and the order in which destinations are read.
    let rows = [
        (900, NOTICE, at(9)),
        (300, NOTICE, at(5)),
        (200, NOTICE, at(5)),
        (400, other, at(5)),
        (100, NOTICE, at(5)),
        (500, NOTICE, next),
    ];
    let claims: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(i, &(id, inbox, available))| {
            (
                ClaimId(i as u64),
                ClaimIr {
                    notice: Some(NoticeIr {
                        inbox,
                        available,
                        ..notice(id, 0)
                    }),
                    ..claim(BUYER, FUND, 1, None)
                },
            )
        })
        .collect();
    let mut ir = model(
        [5, 0, 0],
        &claims,
        &[
            (1, ClaimId(0), 0),
            (2, ClaimId(1), 1),
            (3, ClaimId(3), 2),
            (4, ClaimId(4), 3),
            (5, ClaimId(5), 5),
        ],
    );
    ir.schedule.inboxes.insert(
        other,
        InboxIr {
            recipient: CHECKER,
            sources: [LEDGER].into(),
            payload: EventType::Claim,
            policy: InboxPolicy::Collect,
        },
    );
    ir
}

#[test]
fn dense_notice_suffix_preserves_batch_boundaries_and_delivery_order_on_retry() {
    // The first route never fires. The other three are all pending,
    // with one delivery at (5, 0) and two at (5, 1) in reverse issue order.
    let claims: Vec<_> = [100, 200, 400, 300]
        .into_iter()
        .enumerate()
        .map(|(i, id)| {
            let mut route = notice(id, 5);
            route.available.batch = u32::from(i >= 2);
            (
                ClaimId(i as u64),
                ClaimIr {
                    notice: Some(route),
                    ..claim(BUYER, FUND, 1, None)
                },
            )
        })
        .collect();
    let ir = model(
        [3, 0, 0],
        &claims,
        &[(1, ClaimId(1), 1), (2, ClaimId(2), 2), (3, ClaimId(3), 3)],
    );
    let plan = compile_settlement(&ir).unwrap();
    let mut run = start(&plan, &ir);
    while let Some(stage) = run.stage_next(3).unwrap() {
        stage.commit();
    }
    assert_eq!(run.pending(), 3);
    let first = run.stage_next(5).unwrap().unwrap().commit();
    assert_eq!(first.instant(), at(5));
    assert_eq!(first.delivered_notices().len(), 1);
    assert_eq!(
        first.delivered_notices().next().unwrap().id,
        DeliveryId(200)
    );
    let expected = [(DeliveryId(300), at(3)), (DeliveryId(400), at(2))];
    {
        let attempt = run.stage_next(5).unwrap().unwrap();
        assert_eq!(
            attempt.instant(),
            LogicalInstant {
                second: 5,
                batch: 1
            }
        );
        assert!(attempt.inbox(CHECKER, NOTICE).is_empty());
        assert!(
            attempt
                .inbox(POLICY, NOTICE)
                .map(|d| (d.id, d.occurred))
                .eq(expected)
        );
    }
    assert_eq!(run.pending(), 2);
    let second = run.stage_next(5).unwrap().unwrap().commit();
    assert!(
        second
            .delivered_notices()
            .map(|d| (d.id, d.occurred))
            .eq(expected)
    );
    assert_eq!(run.pending(), 0);
}

#[test]
fn mixed_due_set_is_repeatable_and_new_issues_can_precede_the_old_successor() {
    let ir = mixed_due_model();
    let other = InboxId(3);
    let next = LogicalInstant {
        second: 5,
        batch: 1,
    };
    let plan = compile_settlement(&ir).unwrap();
    let mut run = start(&plan, &ir);
    while let Some(stage) = run.stage_next(4).unwrap() {
        stage.commit();
    }
    assert_eq!(run.pending(), 5);
    {
        let abandoned = std::mem::ManuallyDrop::new(run.stage_next(5).unwrap().unwrap());
        let mut policy = abandoned.inbox(POLICY, NOTICE);
        assert_eq!(policy.len(), 2);
        assert_eq!(policy.next().unwrap().id, DeliveryId(100));
        assert_eq!(policy.len(), 1);
        assert!(abandoned.inbox(POLICY, other).is_empty());
        assert!(abandoned.inbox(CHECKER, NOTICE).is_empty());
        assert_eq!(
            abandoned.inbox(CHECKER, other).next().unwrap().id,
            DeliveryId(400)
        );
        assert_eq!(abandoned.inbox(LEDGER, REQUEST).len(), 1);
    }
    assert_eq!((run.pending(), run.sequence()), (5, 4));
    let batch = run.stage_next(5).unwrap().unwrap().commit();
    assert_eq!(
        batch
            .inbox(POLICY, NOTICE)
            .map(|d| (d.id, d.occurred))
            .collect::<Vec<_>>(),
        [(DeliveryId(100), at(3)), (DeliveryId(300), at(1))]
    );
    assert_eq!(batch.inbox(CHECKER, other).len(), 1);
    assert_eq!((run.pending(), run.next_instant()), (2, Some(next)));
    {
        let retry = run.stage_next(5).unwrap().unwrap();
        assert_eq!(retry.inbox(POLICY, NOTICE).next().unwrap().occurred, at(5));
    }
    assert_eq!(run.latest().unwrap().inbox(POLICY, NOTICE).len(), 2);
    for (instant, id) in [(next, 500), (at(9), 900)] {
        let batch = run.stage_next(instant.second).unwrap().unwrap().commit();
        assert_eq!(batch.instant(), instant);
        let mut notices = batch.inbox(POLICY, NOTICE);
        assert_eq!(notices.next().unwrap().id, DeliveryId(id));
        assert!(notices.next().is_none());
    }
    assert_eq!(run.next_instant(), None);
    assert_eq!(cash(&run), [0, 5, 0]);
}

// The same flow uses direct groups with three accounts and sorted postings
// when unrelated accounts make a full group index wasteful.
fn pad_accounts(ir: &mut ModelIr, count: u64) {
    for id in 1..=count {
        ir.ledger.as_mut().unwrap().accounts.insert(
            AccountId(id),
            AccountIr {
                opening_minor: 123,
                reader: None,
            },
        );
    }
}

#[test]
fn active_groups_and_sorted_postings_preserve_every_request_and_retry() {
    let c9 = ClaimId(9);
    let c10 = ClaimId(10);
    for padding in [0, 8] {
        let mut ir = model(
            [5, 0, 7],
            &[
                (C7, claim(BUYER, FUND, 7, Some(0))),
                (C8, claim(BUYER, THIRD, 5, Some(1))),
                (c9, claim(THIRD, BUYER, 7, None)),
                (c10, claim(FUND, THIRD, 7, None)),
            ],
            &[
                (1, C7, 0),
                (2, C7, 0),
                (3, C8, 0),
                (4, c9, 0),
                (5, c10, 0),
                (6, C7, 1),
                (7, C8, 1),
                (8, c10, 1),
                (9, c10, 2),
            ],
        );
        pad_accounts(&mut ir, padding);
        let plan = compile_settlement(&ir).unwrap();
        assert_eq!((plan.max_requests(), plan.max_payments()), (5, 4));
        let mut run = start(&plan, &ir);
        let first = run.stage_next(0).unwrap().unwrap().commit();
        assert_eq!(first.accounts_touched(), 2);
        let trace: Vec<_> = first.outcomes().collect();
        assert_eq!(
            trace
                .iter()
                .map(|o| (o.delivery.0, o.status))
                .collect::<Vec<_>>(),
            [
                (1, SettlementStatus::InsufficientFunds),
                (2, SettlementStatus::DuplicateRequest),
                (3, SettlementStatus::Paid),
                (5, SettlementStatus::InsufficientFunds),
                (4, SettlementStatus::Paid),
            ]
        );
        assert_eq!(cash(&run), [7, 0, 5]);
        for _ in 0..2 {
            let _ = std::mem::ManuallyDrop::new(run.stage_next(1).unwrap().unwrap());
            assert!(run.latest().unwrap().outcomes().eq(trace.iter().copied()));
            assert_eq!(cash(&run), [7, 0, 5]);
            assert_eq!((run.pending(), run.sequence()), (4, 1));
        }
        let second = run.stage_next(1).unwrap().unwrap().commit();
        assert_eq!(second.accounts_touched(), 2);
        assert!(second.outcomes().rev().map(|o| o.status).eq([
            SettlementStatus::InsufficientFunds,
            SettlementStatus::AlreadySettled,
            SettlementStatus::Paid,
        ]));
        assert_eq!(cash(&run), [0, 7, 5]);
        run.stage_next(2).unwrap().unwrap().commit();
        assert_eq!(cash(&run), [0, 0, 12]);
        assert_eq!(run.pending(), 0);
        for id in 1..=padding {
            assert_eq!(run.balance(LEDGER, AccountId(id)), Some(123));
        }
    }
}

#[test]
fn first_overflow_is_stable_even_when_the_highest_account_is_touched_first() {
    for padding in [0, 8] {
        let mut ir = model(
            [2, i64::MAX, i64::MAX],
            &[
                (C7, claim(BUYER, THIRD, 1, Some(0))),
                (C8, claim(BUYER, FUND, 1, Some(1))),
            ],
            &[(1, C7, 1), (2, C8, 1)],
        );
        pad_accounts(&mut ir, padding);
        let plan = compile_settlement(&ir).unwrap();
        let mut run = start(&plan, &ir);
        for _ in 0..2 {
            assert!(matches!(
                run.stage_next(1),
                Err(PostingError::BalanceOverflow(FUND))
            ));
            assert_eq!(cash(&run), [2, i64::MAX, i64::MAX]);
            assert_eq!((run.sequence(), run.pending()), (0, 2));
        }
    }
}

#[test]
fn repeated_uses_reserve_one_payment_and_keep_the_exact_batch_boundary() {
    let requests: Vec<_> = (1000..1259)
        .map(|id| (id, C7, u64::from(id >= 1257)))
        .collect();
    let ir = model([5000, 0, 0], &[(C7, c7())], &requests);
    let plan = compile_settlement(&ir).unwrap();
    assert_eq!((plan.max_requests(), plan.max_payments()), (257, 1));
    let mut run = start(&plan, &ir);
    let first = run.stage_next(0).unwrap().unwrap().commit();
    assert_eq!(first.external_deliveries().len(), 257);
    assert_eq!(first.outcomes().len(), 257);
    assert!(
        first
            .outcomes()
            .skip(1)
            .all(|o| o.status == SettlementStatus::DuplicateRequest)
    );
    let next = run.stage_next(1).unwrap().unwrap().commit();
    assert_eq!(next.external_deliveries().len(), 2);
    assert_eq!(next.outcomes().len(), 2);
    assert!(
        next.outcomes()
            .all(|o| o.status == SettlementStatus::AlreadySettled)
    );
    let notice = run.stage_next(5).unwrap().unwrap().commit();
    assert_eq!(notice.outcomes().len(), 0);
    assert_eq!(notice.inbox(POLICY, NOTICE).len(), 1);
}
