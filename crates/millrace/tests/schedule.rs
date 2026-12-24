#[path = "schedule/host.rs"]
mod host;
#[path = "../examples/settlement/scenario.rs"]
mod scenario;

use millrace::{
    ClaimId, Currency, DeliveryId, DeliveryIr, DuplicateEventDeclaration, EventPayload, EventQueue,
    EventType, InboxId, InboxIr, InboxPolicy, InstanceId, LogicalInstant, ModelBuilder, ModelIr,
    OccurrenceId, OccurrenceIr, ScheduleError, SchedulePlan, compile_schedule,
    lower_to_schedule_plan, validate_schedule,
};
use scenario::{DEADLINE, Timing, evaluate};

const SOURCE: InstanceId = InstanceId(11);
const OTHER: InstanceId = InstanceId(12);
const FUND: InstanceId = InstanceId(21);
const CHECKER: InstanceId = InstanceId(22);
const POLICY: InboxId = InboxId(1);
const DIRECT: InboxId = InboxId(2);
const SETTLED: OccurrenceId = OccurrenceId(7);
const CLAIM: EventPayload = EventPayload::Claim(ClaimId(7));

fn at(second: u64, batch: u32) -> LogicalInstant {
    LogicalInstant { second, batch }
}

fn inbox(recipient: InstanceId, policy: InboxPolicy) -> InboxIr {
    InboxIr {
        recipient,
        sources: [SOURCE].into(),
        payload: EventType::Claim,
        policy,
    }
}

fn delivery(inbox: InboxId, available: LogicalInstant) -> DeliveryIr {
    DeliveryIr {
        occurrence: SETTLED,
        inbox,
        available,
        rank: None,
    }
}

fn occurrence() -> OccurrenceIr {
    OccurrenceIr {
        source: SOURCE,
        at: at(10, 1),
        payload: CLAIM,
    }
}

fn notification() -> ModelBuilder {
    let mut model = ModelBuilder::new();
    model
        .declare_delivery(DeliveryId(1), delivery(POLICY, at(12, 0)))
        .unwrap();
    model
        .declare_delivery(DeliveryId(9), delivery(DIRECT, at(10, 1)))
        .unwrap();
    model.declare_occurrence(SETTLED, occurrence()).unwrap();
    model
        .declare_inbox(POLICY, inbox(FUND, InboxPolicy::Collect))
        .unwrap();
    model
        .declare_inbox(DIRECT, inbox(CHECKER, InboxPolicy::Collect))
        .unwrap();
    model
}

#[test]
fn same_occurrence_has_independent_delivery_times_and_authority() {
    let model = notification();
    let plan = compile_schedule(model.as_ir()).unwrap();
    let mut queue = EventQueue::new(&plan);
    let other = EventQueue::new(&plan);
    assert!(queue.stage_next(9).is_none());
    assert_eq!(queue.pending(), 2);
    let due = queue.stage_next(10).unwrap();
    assert_eq!(due.instant(), at(10, 1));
    assert!(due.inbox(FUND, POLICY).is_empty());
    assert!(due.inbox(FUND, DIRECT).is_empty());
    let first = due.commit();
    assert_eq!(first.sequence(), 1);
    let direct = first.inbox(CHECKER, DIRECT)[0];
    assert_eq!(
        (direct.id, direct.occurrence, direct.payload),
        (DeliveryId(9), SETTLED, CLAIM)
    );
    assert!(queue.stage_next(11).is_none());
    assert_eq!(queue.inbox(FUND, POLICY).len(), 0);
    {
        let abandoned = queue.stage_next(12).unwrap();
        assert_eq!(abandoned.inbox(FUND, POLICY)[0].id, DeliveryId(1));
        assert!(abandoned.inbox(CHECKER, POLICY).is_empty());
    }
    assert_eq!(queue.latest(), Some(first));
    assert_eq!((queue.sequence(), queue.pending()), (1, 1));
    assert_eq!(queue.inbox(FUND, POLICY).len(), 0);
    let published = queue.stage_next(12).unwrap().commit();
    assert_eq!(published.sequence(), 2);
    let notice = published.inbox(FUND, POLICY)[0];
    assert_eq!(
        (notice.occurrence, notice.occurred, notice.available),
        (SETTLED, at(10, 1), at(12, 0))
    );
    assert_eq!(queue.inbox(FUND, POLICY).collect::<Vec<_>>(), [&notice]);
    assert_eq!(queue.inbox(CHECKER, DIRECT).collect::<Vec<_>>(), [&direct]);
    assert_eq!(queue.inbox(FUND, DIRECT).len(), 0);
    assert!(queue.stage_next(u64::MAX).is_none());
    assert_eq!((other.pending(), other.sequence()), (2, 0));
    assert_eq!(other.inbox(FUND, POLICY).len(), 0);
}

#[test]
fn rank_resolves_only_the_due_inbox_and_insertion_order_has_no_effect() {
    let build = |order: [u64; 4]| {
        let mut model = ModelBuilder::new();
        model
            .declare_inbox(POLICY, inbox(FUND, InboxPolicy::FirstByRank))
            .unwrap();
        model
            .declare_inbox(DIRECT, inbox(FUND, InboxPolicy::Collect))
            .unwrap();
        for n in order {
            let (port, batch, rank) = match n {
                1 => (POLICY, 1, Some(90)),
                2 => (POLICY, 1, Some(10)),
                3 => (POLICY, 2, Some(10)),
                _ => (DIRECT, 1, None),
            };
            let event = OccurrenceId(n);
            model
                .declare_occurrence(
                    event,
                    OccurrenceIr {
                        payload: EventPayload::Claim(ClaimId(n)),
                        ..occurrence()
                    },
                )
                .unwrap();
            model
                .declare_delivery(
                    DeliveryId(n),
                    DeliveryIr {
                        occurrence: event,
                        rank,
                        ..delivery(port, at(10, batch))
                    },
                )
                .unwrap();
        }
        compile_schedule(model.as_ir()).unwrap()
    };
    let a = build([1, 2, 3, 4]);
    let b = build([4, 3, 2, 1]);
    assert_eq!(a, b);
    for plan in [&a, &b] {
        let mut queue = EventQueue::new(plan);
        let stage = queue.stage_next(10).unwrap();
        assert_eq!(stage.inbox(FUND, POLICY).len(), 1);
        assert_eq!(stage.inbox(FUND, POLICY)[0].id, DeliveryId(2));
        assert_eq!(stage.inbox(FUND, DIRECT)[0].id, DeliveryId(4));
        let committed = stage.commit();
        assert_eq!(committed.deliveries().len(), 3);
        assert_eq!(committed.inbox(FUND, POLICY)[0].id, DeliveryId(2));
        assert_eq!(queue.next_instant(), Some(at(10, 2)));
        assert_eq!(queue.stage_next(10).unwrap().commit().sequence(), 2);
        let visible: Vec<_> = queue.inbox(FUND, POLICY).map(|d| d.id).collect();
        assert_eq!(visible, [DeliveryId(2), DeliveryId(3)]);
        assert_eq!(queue.pending(), 0);
    }
}

#[test]
fn equal_payloads_remain_distinct_and_duplicate_ids_cannot_replace_work() {
    let mut model = notification();
    assert_eq!(
        model.declare_delivery(DeliveryId(1), delivery(DIRECT, at(10, 1))),
        Err(DuplicateEventDeclaration::Delivery(DeliveryId(1)))
    );
    assert_eq!(
        model.declare_occurrence(
            SETTLED,
            OccurrenceIr {
                source: OTHER,
                ..occurrence()
            }
        ),
        Err(DuplicateEventDeclaration::Occurrence(SETTLED))
    );
    assert_eq!(
        model.declare_inbox(POLICY, inbox(CHECKER, InboxPolicy::FirstByRank)),
        Err(DuplicateEventDeclaration::Inbox(POLICY))
    );
    model
        .declare_occurrence(OccurrenceId(8), occurrence())
        .unwrap();
    model
        .declare_delivery(
            DeliveryId(2),
            DeliveryIr {
                occurrence: OccurrenceId(8),
                ..delivery(POLICY, at(12, 0))
            },
        )
        .unwrap();
    let plan = compile_schedule(model.as_ir()).unwrap();
    let mut queue = EventQueue::new(&plan);
    queue.stage_next(12).unwrap().commit();
    let messages = queue.stage_next(12).unwrap().commit().inbox(FUND, POLICY);
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].payload, messages[1].payload);
    assert_ne!(messages[0].occurrence, messages[1].occurrence);
    let copy = plan.deliveries()[0];
    assert!(SchedulePlan::from_parts(Box::new([copy, copy])).is_none());
}

#[test]
fn invalid_routes_times_and_conflicts_are_diagnosed_by_use() {
    let mut ir = notification().into_ir();
    let report = |ir: &ModelIr| compile_schedule(ir).unwrap_err();
    let id = DeliveryId(1);
    let entry = |time| delivery(POLICY, time);
    ir.schedule.deliveries.insert(id, entry(at(10, 0)));
    assert!(matches!(
        report(&ir),
        ScheduleError::PrematureDelivery {
            delivery: DeliveryId(1),
            occurrence: SETTLED,
            ..
        }
    ));
    ir.schedule.deliveries.insert(id, entry(at(10, 1)));
    let port = ir.schedule.inboxes.get_mut(&POLICY).unwrap();
    port.sources = [OTHER].into();
    assert_eq!(
        report(&ir),
        ScheduleError::UnauthorisedSource {
            delivery: id,
            inbox: POLICY,
            source: SOURCE
        }
    );
    ir.schedule
        .inboxes
        .insert(POLICY, inbox(FUND, InboxPolicy::FirstByRank));
    assert_eq!(
        report(&ir),
        ScheduleError::MissingRank {
            delivery: id,
            inbox: POLICY
        }
    );
    let ranked = DeliveryIr {
        rank: Some(1),
        ..entry(at(10, 1))
    };
    ir.schedule.deliveries.insert(id, ranked);
    ir.schedule.deliveries.insert(DeliveryId(3), ranked);
    assert_eq!(
        report(&ir),
        ScheduleError::AmbiguousRank {
            inbox: POLICY,
            first: id,
            second: DeliveryId(3),
            rank: 1
        }
    );
    ir.schedule
        .inboxes
        .insert(POLICY, inbox(FUND, InboxPolicy::Collect));
    assert_eq!(
        report(&ir),
        ScheduleError::UnexpectedRank {
            delivery: id,
            inbox: POLICY
        }
    );
    ir.schedule.inboxes.remove(&POLICY);
    assert_eq!(
        report(&ir),
        ScheduleError::UnknownInbox {
            delivery: id,
            inbox: POLICY
        }
    );
    ir.schedule.occurrences.clear();
    assert_eq!(
        report(&ir),
        ScheduleError::UnknownOccurrence {
            delivery: id,
            occurrence: SETTLED
        }
    );
}

#[test]
fn direct_ir_and_builder_share_the_same_currency_and_source_checks() {
    let mut ir = ModelIr::default();
    let port = || InboxIr {
        payload: EventType::Money(Currency::SEK),
        ..inbox(FUND, InboxPolicy::Collect)
    };
    let event = OccurrenceIr {
        payload: EventPayload::Money {
            currency: Currency::EUR,
            minor_units: 50,
        },
        ..occurrence()
    };
    let use_site = delivery(POLICY, at(10, 1));
    ir.schedule.inboxes.insert(POLICY, port());
    ir.schedule.occurrences.insert(SETTLED, event);
    ir.schedule.deliveries.insert(DeliveryId(8), use_site);
    let mut model = ModelBuilder::new();
    model.declare_inbox(POLICY, port()).unwrap();
    model.declare_occurrence(SETTLED, event).unwrap();
    model.declare_delivery(DeliveryId(8), use_site).unwrap();
    let error = compile_schedule(&ir).unwrap_err();
    assert_eq!(
        error,
        ScheduleError::IncompatiblePayload {
            delivery: DeliveryId(8),
            occurrence: SETTLED,
            inbox: POLICY,
            expected: EventType::Money(Currency::SEK),
            actual: EventType::Money(Currency::EUR)
        }
    );
    assert_eq!(compile_schedule(model.as_ir()).unwrap_err(), error);
    ir.schedule.inboxes.get_mut(&POLICY).unwrap().payload = EventType::Money(Currency::EUR);
    let validated = validate_schedule(&ir).unwrap();
    assert_eq!(
        lower_to_schedule_plan(&validated),
        compile_schedule(&ir).unwrap()
    );
}

#[test]
fn deadline_reads_only_previously_committed_cash_regardless_of_notice_delay() {
    for (second, batch, check_batch, expected) in [
        (DEADLINE - 60, 0, 1, 0),
        (DEADLINE, 0, 1, 0),
        (DEADLINE, 0, 0, 4_000),
        (DEADLINE, 1, 0, 4_000),
        (DEADLINE + 60, 0, 1, 4_000),
    ] {
        for delay in [120, 3600] {
            let notice = at(DEADLINE + delay, 0);
            let result = evaluate(Timing {
                settlement: at(second, batch),
                check_batch,
                notice,
            })
            .unwrap();
            assert_eq!(result.shortfall_ore, expected);
            assert_eq!(result.notice_at, notice);
            assert_eq!(
                (result.buyer_ore, result.fund_ore, result.outstanding_ore),
                (3_000, 11_000, 0)
            );
        }
    }
}

#[test]
fn empty_calendar_and_last_representable_instant_need_no_sentinels() {
    let empty = compile_schedule(&ModelIr::default()).unwrap();
    assert!(EventQueue::new(&empty).stage_next(u64::MAX).is_none());
    let mut model = notification().into_ir();
    let last = at(u64::MAX, u32::MAX);
    model
        .schedule
        .deliveries
        .insert(DeliveryId(1), delivery(POLICY, last));
    let plan = compile_schedule(&model).unwrap();
    let mut queue = EventQueue::new(&plan);
    queue.stage_next(u64::MAX - 1).unwrap().commit();
    assert!(queue.stage_next(u64::MAX - 1).is_none());
    assert_eq!(queue.stage_next(u64::MAX).unwrap().commit().instant(), last);
    assert_eq!(queue.pending(), 0);
}

#[test]
fn scalar_inbox_rejects_simultaneous_updates_instead_of_choosing_by_id() {
    let mut model = notification().into_ir();
    model.schedule.inboxes.get_mut(&POLICY).unwrap().policy = InboxPolicy::Single;
    model
        .schedule
        .deliveries
        .insert(DeliveryId(2), delivery(POLICY, at(12, 0)));
    assert_eq!(
        compile_schedule(&model).unwrap_err(),
        ScheduleError::MultipleDeliveries {
            inbox: POLICY,
            first: DeliveryId(1),
            second: DeliveryId(2)
        }
    );
    model
        .schedule
        .deliveries
        .get_mut(&DeliveryId(2))
        .unwrap()
        .available = at(12, 1);
    let plan = compile_schedule(&model).unwrap();
    let mut queue = EventQueue::new(&plan);
    while let Some(stage) = queue.stage_next(12) {
        stage.commit();
    }
    assert_eq!(queue.inbox(FUND, POLICY).len(), 2);
}

#[test]
fn failed_or_abandoned_check_preserves_both_publications_and_can_retry() {
    use host::{bind_checker, load_checker};
    use millrace::{
        ActivationError, ArithmeticError, BytecodeBackend, Column, ColumnId, EvalError,
        OpeningBalances, PreparedModel, RESULT_VERSION, Selection, SettlementRun, Target,
        compile_output, compile_settlement, project_results,
    };
    use scenario::{CASH, SHORTFALL};

    let model = scenario::build(Timing {
        settlement: at(DEADLINE, 0),
        check_batch: 0,
        notice: at(DEADLINE + 1, 0),
    })
    .unwrap();
    let model = host::unscheduled(model);
    let ledger = model.ledger.as_ref().unwrap();
    let plan = compile_settlement(&model).unwrap();
    let opening = OpeningBalances::bind(&plan, ledger.currency, ledger.openings()).unwrap();
    let mut queue = SettlementRun::new(&opening);
    let expression = compile_output(&model, SHORTFALL).unwrap();
    let prepared = PreparedModel::prepare(
        &expression,
        &BytecodeBackend {
            instruction_limit: 16,
        },
        Target {
            max_lanes: 1.try_into().unwrap(),
        },
    )
    .unwrap();
    let mut checker = bind_checker(&prepared, 1, 3).unwrap();
    let one = Selection::Dense { start: 0, count: 1 };
    checker.activate(one).unwrap();
    let prior = project_results(&checker, RESULT_VERSION)
        .unwrap()
        .explain(0)
        .unwrap();
    let before = (queue.pending(), queue.sequence(), queue.next_instant());
    // A real arithmetic error occurs after the transfer has been staged.
    load_checker(&mut checker, 6000, i64::MIN).unwrap();
    for _ in 0..2 {
        let payment = queue.stage_next(DEADLINE).unwrap().unwrap();
        assert!(matches!(
            payment.stage_check(&mut checker, one),
            Err(ActivationError::Evaluation(EvalError::Arithmetic {
                reason: ArithmeticError::Overflow,
                ..
            }))
        ));
        assert_eq!(
            (queue.pending(), queue.sequence(), queue.next_instant()),
            before
        );
        assert!(queue.latest().is_none());
        assert_eq!(queue.balance(scenario::CHECKER, scenario::FUND), Some(6000));
        assert_eq!(
            project_results(&checker, RESULT_VERSION)
                .unwrap()
                .explain(0)
                .unwrap(),
            prior
        );
    }

    let payment = queue.stage_next(DEADLINE).unwrap().unwrap();
    let cash = payment.balance(scenario::CHECKER, scenario::FUND).unwrap();
    let mail = payment
        .inbox(scenario::CHECKER, scenario::DUE)
        .next()
        .unwrap();
    load_checker(&mut checker, cash, host::amount(&mail)).unwrap();
    // No cleanup is required to restore the previous evidence.
    let _ = std::mem::ManuallyDrop::new(
        payment
            .stage_check(&mut checker, Selection::Sparse(&[0]))
            .unwrap(),
    );
    assert_eq!(
        (queue.pending(), queue.sequence(), queue.next_instant()),
        before
    );
    assert_eq!(
        project_results(&checker, RESULT_VERSION)
            .unwrap()
            .explain(0)
            .unwrap(),
        prior
    );
    checker.reset_worker();

    let (paid, check) = queue
        .stage_next(DEADLINE)
        .unwrap()
        .unwrap()
        .stage_check(&mut checker, one)
        .unwrap()
        .commit();
    assert_eq!((paid.sequence(), check.sequence()), (1, 2));
    assert!(matches!(
        check.column(SHORTFALL),
        Some(Column::Integer([4000]))
    ));
    assert!(matches!(
        check.input(ColumnId(CASH.0)),
        Some(Column::Integer([6000]))
    ));
    assert_eq!(
        queue.balance(scenario::CHECKER, scenario::FUND),
        Some(11000)
    );
    let evidence = project_results(&checker, RESULT_VERSION)
        .unwrap()
        .explain(0)
        .unwrap();
    load_checker(&mut checker, 11000, 10000).unwrap();
    let notice = queue.stage_next(DEADLINE + 1).unwrap().unwrap();
    assert_eq!(notice.inbox(scenario::POLICY, scenario::NOTICE).len(), 1);
    assert!(matches!(
        notice.stage_check(&mut checker, Selection::Sparse(&[1])),
        Err(ActivationError::Evaluation(EvalError::InvalidRow {
            lane: 0
        }))
    ));
    assert_eq!(queue.latest().unwrap().sequence(), 1);
    assert_eq!(
        project_results(&checker, RESULT_VERSION)
            .unwrap()
            .explain(0)
            .unwrap(),
        evidence
    );
    let notice = queue.stage_next(DEADLINE + 1).unwrap().unwrap().commit();
    assert_eq!(notice.inbox(scenario::POLICY, scenario::NOTICE).len(), 1);
    assert_eq!(queue.pending(), 0);
}
