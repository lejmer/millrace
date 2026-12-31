#[path = "../examples/dynamics/scenario.rs"]
mod scenario;

use millrace::dynamics::{
    ActionIr, CancellationRule, EffectIr, Fault, Kind, Outcome, Posting, Progress, ReadIr, Run, ScenarioIr, Time,
    Value, compile_scenario,
};
use scenario::{DEADLINE, delivery, funding, route, sek};

#[test]
fn same_tick_successors_use_the_entire_event_counter() {
    let batch = u64::from(u32::MAX) + 1;
    let at = Time::new(DEADLINE, batch);

    assert_eq!(Time::new(DEADLINE, batch - 1).after(0), Some(at));
    assert_eq!(Time::new(DEADLINE, u64::MAX).after(0), None);

    let plan = compile_scenario(funding(120, batch)).unwrap();
    let mut run = Run::new(&plan).unwrap();

    run.advance(DEADLINE, &mut ()).unwrap();
    assert!(run.trace().iter().any(|event| event.at == at));
}

#[test]
fn continuous_capacity_deadline_and_disclosure() {
    for (delay, batch, cash) in [(60, 1, 100), (120, 1, 60), (120, 2, 100)] {
        for split in [600, 31, 1] {
            let mut s = funding(delay, batch);

            s.processes[0].max_step = split;

            let plan = compile_scenario(s).unwrap();
            let mut r = Run::new(&plan).unwrap();

            r.advance(DEADLINE, &mut ()).unwrap();

            let hits: Vec<_> = r
                .trace()
                .iter()
                .filter(|x| x.outcome == Outcome::Crossing(0))
                .map(|x| x.at.tick)
                .collect();

            assert_eq!(hits, [DEADLINE - 120]);
            assert_eq!(r.balances(), [8000, 10000, 6000]);

            assert!(
                r.trace()
                    .iter()
                    .any(|x| x.outcome == Outcome::Record(sek(cash)) && x.at == Time::new(DEADLINE, batch))
            );

            r.advance(DEADLINE + 60, &mut ()).unwrap();
            assert_eq!(r.balances(), [3000, 15000, 6000]);
            assert_eq!(r.posted(), [true, true]);
            assert_eq!(r.exposure(0), Some((0, 1, 0)));
            assert_eq!(r.exposure(1), Some((1, 2, 4000)));

            assert_eq!(
                r.process(0),
                Some(if delay == 60 {
                    50.
                } else {
                    60.
                })
            );

            assert!(r.inbox(1, 5).unwrap().is_empty());
            assert_eq!(r.inbox(0, 5).unwrap_err(), Fault::Access);
            assert_eq!(r.pending(), 1);
            r.advance(DEADLINE + 120, &mut ()).unwrap();

            assert_eq!(
                r.inbox(1, 5).unwrap()[0].fields.iter().collect::<Vec<_>>(),
                [Value::Bool(true), sek(50)]
            );
        }
    }
}

#[test]
fn retry_and_resume_every_boundary() {
    let plan = compile_scenario(funding(60, 1)).unwrap();
    let end = DEADLINE + 120;
    let mut control = Run::new(&plan).unwrap();

    control.advance(end, &mut ()).unwrap();

    let mut run = Run::new(&plan).unwrap();
    let mut outstanding = false;

    loop {
        let mut saved = run.checkpoint().unwrap();

        if run.try_step(end, &mut (), |_| Err(Fault::Cancellation)) == Ok(Progress::Complete) {
            break;
        }

        assert_eq!(saved, run.checkpoint().unwrap());
        run = Run::restore(&plan, &saved).unwrap();
        saved[50] ^= 1;
        assert_eq!(Run::restore(&plan, &saved).err().unwrap().fault, Fault::Checkpoint);

        let step = run.step(end, &mut ()).unwrap();

        if step == Progress::Batch(Time::new(DEADLINE - 60, 0)) {
            outstanding = true;
            assert_eq!(run.pending(), 3);
            assert_eq!(run.posted(), [false, false]);
        }
    }

    assert!(outstanding);
    assert_eq!(run.checkpoint(), control.checkpoint());

    let other = compile_scenario(funding(120, 1)).unwrap();

    assert_eq!(
        Run::restore(&other, &run.checkpoint().unwrap()).err().unwrap().fault,
        Fault::Revision
    );
}

#[test]
fn reject_forbidden_dormant_reads_duplicates_and_duplicate_consumption() {
    let mut s = funding(60, 1);

    s.routes[2].actions.push(ActionIr {
        key: 0,
        when: Some(ReadIr::Literal(Value::Bool(false))),
        effect: EffectIr::Record(ReadIr::Present(5)),
    });

    assert_eq!(compile_scenario(s).unwrap_err().fault, Fault::Access);

    let mut s = funding(60, 1);

    s.events.push(s.events[0].clone());
    assert_eq!(compile_scenario(s).unwrap_err().fault, Fault::Duplicate);

    let mut s = funding(60, 1);

    s.events.push(delivery(8, 4, DEADLINE + 61));

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();

    assert_eq!(r.advance(DEADLINE + 120, &mut ()).unwrap_err().fault, Fault::Duplicate);
    assert_eq!(r.balances(), [3000, 15000, 6000]);
    assert_eq!(r.pending(), 2);
}

fn simple() -> ScenarioIr {
    ScenarioIr {
        actors: vec!["Venue".into()],
        ticks_per_second: 1,
        batch_limit: 4,
        work_limit: 60,
        ..ScenarioIr::default()
    }
}

#[test]
fn cancellation_ties_and_feedback() {
    for (policy, count) in [
        (CancellationRule::CancelFirst, 0),
        (CancellationRule::ExecuteFirst, 1),
    ] {
        let mut s = simple();

        s.cancellation = policy;

        s.routes = vec![
            route("Cancel", 0, 0, vec![EffectIr::Cancel(2).into()]),
            route("Execute", 0, 0, vec![]),
        ];

        s.events = vec![delivery(2, 1, 0), delivery(1, 0, 0)];

        let a = compile_scenario(s.clone()).unwrap();

        s.events.reverse();

        let b = compile_scenario(s).unwrap();

        assert_eq!(a.digest, b.digest);

        let mut r = Run::new(&a).unwrap();

        r.advance(0, &mut ()).unwrap();
        assert_eq!(r.inbox(0, 1).unwrap().len(), count);
    }

    let mut s = simple();

    s.routes.push(route(
        "Loop",
        0,
        0,
        vec![EffectIr::Send { route: 0, delay: 0, fields: vec![] }.into()],
    ));

    s.events.push(delivery(1, 0, 0));

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();

    assert_eq!(r.advance(0, &mut ()).unwrap_err().fault, Fault::Feedback);
    assert_eq!((r.pending(), r.sequence()), (1, 4));
}

#[test]
fn priority_reserves_opening_funds() {
    for reverse in [true, false] {
        let mut s = funding(60, 1);

        s.accounts[0].opening = 10000;

        let request = |name, amount, priority| {
            route(
                name,
                0,
                0,
                vec![
                    EffectIr::Transfer {
                        from: ReadIr::Literal(Value::Account(0)),
                        to: ReadIr::Literal(Value::Account(1)),
                        amount: ReadIr::Literal(sek(amount)),
                        posting: Posting::Payment,
                        priority,
                        notice: None,
                    }
                    .into(),
                ],
            )
        };

        s.routes.push(request("Other", 50, Some(2)));
        s.routes.push(request("First", 70, Some(1)));

        s.events = vec![
            delivery(
                if reverse {
                    1
                } else {
                    2
                },
                6,
                s.start,
            ),
            delivery(
                if reverse {
                    2
                } else {
                    1
                },
                7,
                s.start,
            ),
        ];

        let p = compile_scenario(s.clone()).unwrap();
        let mut r = Run::new(&p).unwrap();

        r.advance(s.start, &mut ()).unwrap();
        assert_eq!(r.balances()[0], 3000);
        s.routes[6] = request("Other", 50, None);

        let p = compile_scenario(s.clone()).unwrap();
        let mut r = Run::new(&p).unwrap();
        let before = r.checkpoint();

        assert_eq!(r.advance(s.start, &mut ()).unwrap_err().fault, Fault::Conflict);
        assert_eq!(before, r.checkpoint());
    }
}

#[test]
fn revision_hold_sample_window_and_expiry() {
    let mut s = simple();
    let mut data = route("Quote", 0, 0, vec![]);

    data.fields = vec![Kind::Int];
    data.validity = Some(4);

    s.routes = vec![
        data,
        route(
            "ReadIr",
            0,
            0,
            vec![
                EffectIr::Record(ReadIr::Visible { route: 0, field: 0 }).into(),
                EffectIr::Record(ReadIr::Sample { route: 0, field: 0 }).into(),
                EffectIr::Record(ReadIr::Accumulate {
                    route: 0,
                    field: 0,
                    ticks: 2,
                    include_start: true,
                    include_end: true,
                })
                .into(),
            ],
        ),
        route("Expire", 0, 0, vec![EffectIr::Record(ReadIr::Absent(0)).into()]),
    ];

    for i in 0..=2 {
        let mut quote = delivery(i, 0, i);

        quote.fields.push(Value::Int(i as i64));
        quote.occurrence = 1;
        quote.revision = i;
        s.events.push(quote);
    }

    s.events.extend([delivery(3, 1, 2), delivery(4, 2, 6)]);

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();

    r.advance(6, &mut ()).unwrap();

    let values: Vec<_> = r
        .trace()
        .iter()
        .filter_map(|row| {
            if let Outcome::Record(v) = row.outcome {
                Some(v)
            } else {
                None
            }
        })
        .collect();

    assert_eq!(
        values,
        [
            Value::Int(2),
            Value::Int(2),
            Value::Int(3),
            Value::Bool(true)
        ]
    );
}

#[test]
fn recurring_dates_reject_ambiguous_clocks_without_a_rule() {
    use millrace::dynamics::{CalendarIr, Date, Resolution};

    let mut s = simple();

    s.ticks_per_second = 10;
    s.routes.push(route("Close", 0, 0, vec![]));

    s.calendars.push(CalendarIr {
        route: 0,
        minute: 180,
        batch: 2,
        resolution: Resolution::Reject,
        dates: vec![
            Date { midnight: 0, offsets: vec![3600, 7200] },
            Date { midnight: 86400, offsets: vec![3600] },
        ],
    });

    assert_eq!(compile_scenario(s.clone()).unwrap_err().fault, Fault::Calendar);

    for (resolution, time) in [(Resolution::Earlier, 36000), (Resolution::Later, 72000)] {
        s.calendars[0].resolution = resolution;

        let p = compile_scenario(s.clone()).unwrap();
        let mut r = Run::new(&p).unwrap();

        r.advance(936000, &mut ()).unwrap();

        let times: Vec<_> = r.inbox(0, 0).unwrap().iter().map(|d| d.at).collect();

        assert_eq!(times, [Time::new(time, 2), Time::new(936000, 2)]);
    }

    s.calendars[0].dates[0].offsets.clear();
    assert_eq!(compile_scenario(s.clone()).unwrap_err().fault, Fault::Calendar);
    s.calendars[0].resolution = Resolution::Skip;
    assert_eq!(compile_scenario(s).unwrap().events.len(), 1);
}

#[test]
fn same_instant_deliveries_need_precedence_for_latest_only() {
    let mut s = simple();
    let mut quotes = route("Price", 0, 0, vec![]);

    quotes.fields = vec![Kind::Int];

    s.routes = vec![
        quotes,
        route(
            "ReadPrice",
            0,
            0,
            vec![EffectIr::Record(ReadIr::Visible { route: 0, field: 0 }).into()],
        ),
    ];

    for i in [3, 2] {
        let mut q = delivery(i, 0, 0);

        q.fields.push(Value::Int(i as i64));
        s.events.push(q);
    }

    let p = compile_scenario(s.clone()).unwrap();
    let mut run = Run::new(&p).unwrap();

    run.advance(0, &mut ()).unwrap();
    assert_eq!(run.inbox(0, 0).unwrap().len(), 2);
    s.events.push(delivery(1, 1, 0));

    let p = compile_scenario(s.clone()).unwrap();
    let mut run = Run::new(&p).unwrap();

    assert_eq!(run.advance(0, &mut ()).unwrap_err().fault, Fault::Ordering);
    assert_eq!(run.pending(), 3);
    s.routes[0].ordered = true;
    s.events[0].precedence = Some(0);
    s.events[1].precedence = Some(1);

    let p = compile_scenario(s).unwrap();
    let mut run = Run::new(&p).unwrap();

    run.advance(0, &mut ()).unwrap();
    assert!(run.trace().iter().any(|e| e.outcome == Outcome::Record(Value::Int(2))));
}

#[test]
fn jump_and_rearm_activate_only_in_later_batches() {
    let mut s = funding(60, 1);

    s.routes[0].actions.clear();
    s.processes[0].guard.as_mut().unwrap().rearm = true;

    for (i, delta) in [40., -40., 40.].into_iter().enumerate() {
        s.routes.push(route(
            &format!("Jump{i}"),
            2,
            2,
            vec![
                EffectIr::Jump {
                    process: 0,
                    value: ReadIr::Literal(Value::Real(delta)),
                }
                .into(),
            ],
        ));

        s.events.push(delivery(i as u64, 6 + i, s.start + i as u64));
    }

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();

    r.advance(p.start + 2, &mut ()).unwrap();

    let times: Vec<_> = r.inbox(2, 0).unwrap().iter().map(|e| e.at).collect();

    assert_eq!(times, [Time::new(p.start, 1), Time::new(p.start + 2, 1)]);
}

#[test]
fn compact_delivery_layouts_preserve_the_wire_sequence() {
    use millrace::dynamics::{Delivery, Payload};
    assert!(size_of::<Payload>() <= 32);

    // Six 64-bit counters, the route, optional precedence and the inline payload.
    let header = 6 * size_of::<u64>() + size_of::<usize>() + size_of::<Option<usize>>();

    assert!(size_of::<Delivery>() <= header + 32);

    #[cfg(target_pointer_width = "64")]
    {
        let asset = u32::MAX as usize + 1;

        let values = [
            Value::Int(7),
            Value::Price { unit: asset + 1, asset, minor: 9 },
            Value::Shares { asset, units: 12 },
        ];

        let wide = Payload::from_slice(&values);

        assert!(matches!(wide, Payload::Fields(_)));
        assert!(wide.iter().eq(values));
    }

    for values in [
        vec![],
        vec![Value::Ratio { numerator: 3, denominator: 5 }],
        vec![Value::Bool(true), sek(5)],
        vec![Value::Int(17), Value::Bool(false), sek(11)],
        vec![Value::Int(2), Value::Int(3)],
        vec![
            Value::Int(2),
            Value::Int(3),
            Value::Real(4.),
            Value::Account(0),
        ],
    ] {
        let json = serde_json::to_string(&values).unwrap();
        let data: Payload = serde_json::from_str(&json).unwrap();

        assert_eq!(data.iter().collect::<Vec<_>>(), values);
        assert_eq!(serde_json::to_string(&data).unwrap(), json);
    }
}

#[test]
fn required_history_keeps_only_live_dependencies_across_restore() {
    use millrace::dynamics::Retention;

    let mut s = simple();

    s.work_limit = 500;

    let mut prices = route("Price", 0, 0, vec![]);

    prices.fields = vec![Kind::Int];

    s.routes = vec![
        prices,
        route(
            "Read",
            0,
            0,
            vec![
                EffectIr::Record(ReadIr::Accumulate {
                    route: 0,
                    field: 0,
                    ticks: 3,
                    include_start: true,
                    include_end: true,
                })
                .into(),
            ],
        ),
    ];

    for tick in 0..100 {
        let mut e = delivery(tick, 0, tick);

        e.fields.push(Value::Int(tick as i64));
        s.events.push(e);
    }

    s.events.push(delivery(100, 1, 100));

    let full = compile_scenario(s.clone()).unwrap();
    let mut control = Run::new(&full).unwrap();

    control.advance(110, &mut ()).unwrap();
    s.retention = Retention::Required { archive: vec![1], trace: true };

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();

    r.advance(99, &mut ()).unwrap();
    assert_eq!(r.retained_deliveries(0), Some(4));
    assert_eq!(r.inbox(0, 0).unwrap_err(), Fault::Access);

    let mut restored = Run::restore(&p, &r.checkpoint().unwrap()).unwrap();

    restored.advance(110, &mut ()).unwrap();
    assert_eq!(restored.trace(), control.trace());
    assert_eq!(restored.inbox(0, 1).unwrap().len(), 1);
    assert_eq!(restored.retained_deliveries(0), Some(0));
    assert_eq!(restored.trace().last().unwrap().outcome, Outcome::Record(Value::Int(294)));
}

#[test]
fn unobserved_funding_run_preserves_cash_without_trace() {
    let mut s = funding(60, 1);

    s.retention = millrace::dynamics::Retention::Required { archive: vec![], trace: false };

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();

    r.advance(DEADLINE + 120, &mut ()).unwrap();
    assert_eq!(r.balances(), [3000, 15000, 6000]);
    assert!(r.trace().is_empty());
}

#[test]
fn retaining_an_older_tie_cannot_change_sample_failure_or_replay() {
    use millrace::dynamics::Retention;

    for retention in [
        Retention::Full,
        Retention::Required { archive: vec![], trace: false },
    ] {
        for (read, tick, expected) in [
            (ReadIr::Sample { route: 0, field: 0 }, 2, Fault::Missing),
            (ReadIr::Sample { route: 0, field: 0 }, 1, Fault::Ordering),
            (ReadIr::Visible { route: 0, field: 0 }, 2, Fault::Ordering),
        ] {
            let mut s = simple();

            s.retention = retention.clone();

            let mut data = route("Data", 0, 0, vec![]);

            data.fields.push(Kind::Int);

            s.routes = vec![
                data,
                route("Reader", 0, 0, vec![EffectIr::Record(read).into()]),
            ];

            for i in 0..3 {
                let mut d = delivery(i, 0, 1);

                d.fields.push(Value::Int(i as i64));
                s.events.push(d);
            }

            s.events.push(delivery(3, 1, tick));

            let plan = compile_scenario(s).unwrap();
            let mut run = Run::new(&plan).unwrap();

            run.advance(tick - 1, &mut ()).unwrap();

            let mut other = Run::restore(&plan, &run.checkpoint().unwrap()).unwrap();

            for r in [&mut run, &mut other] {
                assert_eq!(r.advance(tick, &mut ()).unwrap_err().fault, expected);
            }

            assert_eq!(run.checkpoint().unwrap(), other.checkpoint().unwrap());
        }
    }
}

#[test]
fn names_and_event_coordinates_are_unique_without_reordering_the_plan() {
    let mut s = simple();

    s.routes = vec![route("Z", 0, 0, vec![]), route("A", 0, 0, vec![])];
    s.events = vec![delivery(5, 0, 1), delivery(4, 0, 2), delivery(3, 1, 3)];
    s.events[2].occurrence = 5;

    let plan = compile_scenario(s.clone()).unwrap();

    assert_eq!(plan.routes[0].name, "Z");
    assert_eq!(plan.events[0].id, 5);
    s.events[2].route = 0;
    assert_eq!(compile_scenario(s.clone()).unwrap_err().fault, Fault::Duplicate);
    s.events[2].revision = 1;
    compile_scenario(s.clone()).unwrap();
    s.events[2].id = 5;
    assert_eq!(compile_scenario(s.clone()).unwrap_err().fault, Fault::Duplicate);
    s.events.clear();
    s.routes[1].name = "Z".into();
    assert_eq!(compile_scenario(s.clone()).unwrap_err().fault, Fault::Duplicate);
    s.routes.clear();
    s.actors.push("Venue".into());
    assert_eq!(compile_scenario(s).unwrap_err().fault, Fault::Duplicate);
}

#[test]
fn institutional_payloads_pack_only_when_lossless() {
    use millrace::dynamics::Payload;

    let stock = |units| Value::Shares { asset: 9, units };
    let price = |minor| Value::Price { asset: 9, unit: 2, minor };
    let serial = Value::Int(1);

    for (inline, fields) in [
        (true, vec![serial, stock(i64::MAX)]),
        (true, vec![serial, price(i64::MIN), stock(4)]),
        (true, vec![serial, stock(i32::MAX.into()), price(i64::MAX)]),
        (true, vec![serial, Value::Bool(true), stock(10), price(i64::MAX)]),
        (true, vec![serial, price(-10), price(11), stock(2)]),
        (false, vec![serial, price(10), price(i64::MAX), stock(1)]),
        (false, vec![serial, stock(i64::MAX), price(1)]),
        (
            false,
            vec![
                serial,
                Value::Bool(false),
                stock(1),
                Value::Price { unit: 2, asset: 3, minor: 10 },
            ],
        ),
        (false, vec![Value::Int(i64::MAX), Value::Bool(true), stock(10), price(2)]),
    ] {
        let payload = Payload::from_slice(&fields);

        assert_eq!(!matches!(payload, Payload::Fields(_)), inline);
        assert!(payload.iter().eq(fields.iter().copied()));

        let mut built = Payload::new();

        for &v in &fields {
            built.push(v);
        }

        assert_eq!(built, payload);

        let wire = serde_json::to_string(&fields).unwrap();

        assert_eq!(serde_json::to_string(&payload).unwrap(), wire);
        assert_eq!(serde_json::from_str::<Payload>(&wire).unwrap(), payload);
    }
}
