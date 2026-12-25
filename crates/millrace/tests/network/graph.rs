use millrace::dynamics::{
    Account, Delivery, EffectIr, Fault, Kind, Outcome, Posting, ReadIr, RouteIr, Run, ScenarioIr, Time, Value,
    compile_scenario,
};
use millrace::market::Provider;
use millrace::network::{
    Binding, Boundary, Change, Channel, Definition, Input, Link, Multiplicity, NetworkIr, Origin, Output, Port,
    Response, Role, Subsystem, Visits,
};

fn route(name: &str, recipient: u32, fields: Vec<Kind>) -> RouteIr {
    RouteIr {
        name: name.into(),
        source: 0,
        recipient,
        event: name.into(),
        fields,
        validity: None,
        ordered: false,
        call: None,
        actions: vec![],
    }
}

fn reports() -> ScenarioIr {
    let accounts: Vec<_> = [(0, 0, 100), (1, 0, 0), (0, 1, 1000), (2, 1, 0)]
        .into_iter()
        .map(|(owner, unit, opening)| Account { owner, unit, opening, delegates: vec![] })
        .collect();

    let mut origin = route("Trigger", 0, vec![]);

    origin.actions.push(
        EffectIr::Transfer {
            from: ReadIr::Literal(Value::Account(0)),
            to: ReadIr::Literal(Value::Account(1)),
            amount: ReadIr::Literal(Value::Money { unit: 0, minor: 10 }),
            posting: Posting::Payment,
            priority: None,
            notice: None,
        }
        .into(),
    );

    let port = |unit| Port { kind: Kind::Money(unit), channel: Channel::Event };

    let mut n = NetworkIr {
        subsystems: vec![
            Subsystem { key: 5, parent: None },
            Subsystem { key: 6, parent: Some(0) },
            Subsystem { key: 7, parent: Some(0) },
            Subsystem { key: 8, parent: Some(1) },
        ],
        responses: vec![Response::Pass],
        ..Default::default()
    };

    for unit in 0..2 {
        let wire = port(unit);

        n.definitions.push(Definition {
            key: 10 + u64::from(unit),
            input: None,
            output: Some(Output {
                port: wire,
                argument: wire.kind,
                delay: 2,
                policy: 0,
            }),
        });

        n.definitions.push(Definition {
            key: 20 + u64::from(unit),
            input: Some(Input { port: wire, mode: Multiplicity::Collect }),
            output: None,
        });
    }

    for (i, (definition, entity, inbox, subsystem)) in [
        (0, 0, None, 3),
        (1, 1, Some(1), 2),
        (2, 0, None, 1),
        (3, 2, Some(2), 2),
        (1, 2, Some(3), 2),
    ]
    .into_iter()
    .enumerate()
    {
        n.roles.push(Role {
            key: i as u64 + 1,
            entity,
            definition,
            subsystem,
            inbox,
            active: i != 4,
        });

        n.bindings.push(inbox.is_none().then_some(Binding {
            trigger: 0,
            argument: ReadIr::Balance(definition),
            driver: None,
            origin: Origin::Endogenous,
        }));
    }

    n.links = vec![
        Link { key: 11, from: 0, to: 1, active: true },
        Link { key: 12, from: 0, to: 1, active: true },
        Link { key: 13, from: 2, to: 3, active: true },
        Link { key: 14, from: 0, to: 4, active: false },
    ];

    let mut s = ScenarioIr {
        actors: vec!["Bank".into(), "Customer".into(), "Auditor".into()],
        ticks_per_second: 1,
        batch_limit: 10,
        work_limit: 100,
        network: Some(Box::new(n)),
        routes: vec![
            origin,
            route("SEK", 1, vec![Kind::Money(0)]),
            route("EUR", 2, vec![Kind::Money(1)]),
            route("New", 2, vec![Kind::Money(0)]),
        ],
        events: [1, 2]
            .into_iter()
            .map(|id| Delivery {
                id,
                occurrence: id,
                at: Time::new(id, 0),
                route: 0,
                occurred: id,
                revision: 0,
                precedence: None,
                fields: Default::default(),
            })
            .collect(),
        accounts,
        ..Default::default()
    };

    s.market.provider = Some(Provider::issue(8, &s.accounts));

    s
}

#[test]
fn collapse_is_lossless_and_parallel_reports_do_not_repeat_a_payment() {
    let plan = compile_scenario(reports()).unwrap();
    let mut r = Run::new(&plan).unwrap();
    let before = r.checkpoint().unwrap();

    assert_eq!(
        r.boundary(1).unwrap().collect::<Vec<_>>(),
        [
            Boundary { link: 11, from: 1, to: 2, outgoing: true },
            Boundary { link: 12, from: 1, to: 2, outgoing: true },
            Boundary { link: 13, from: 3, to: 4, outgoing: true },
        ]
    );

    assert_eq!(r.boundary(3).unwrap().count(), 2);
    assert_eq!(r.boundary(0).unwrap().count(), 0);

    for b in r.boundary(2).unwrap() {
        assert!(!b.outgoing);

        let p = plan.network.as_ref().unwrap();
        let link = p.links[p.link(b.link).unwrap()];

        assert_eq!((p.roles[link.from as usize].key, p.roles[link.to as usize].key), (b.from, b.to));
    }

    assert_eq!(before, r.checkpoint().unwrap());
    r.advance(4, &mut ()).unwrap();
    assert_eq!(r.balances(), [80, 20, 1000, 0]);
    assert_eq!(r.inbox(1, 1).unwrap().len(), 4);
    assert_eq!(r.inbox(2, 2).unwrap().len(), 2);

    assert_eq!(
        r.inbox(2, 2).unwrap()[0].fields.get(0),
        Some(Value::Money { unit: 1, minor: 1000 })
    );

    assert_eq!(
        r.trace()
            .iter()
            .filter(|r| matches!(r.outcome, Outcome::Payment { accepted: true, .. }))
            .count(),
        2
    );
}

#[test]
fn retirement_is_atomic_keeps_history_and_delivers_previously_bound_work() {
    let plan = compile_scenario(reports()).unwrap();
    let mut r = Run::new(&plan).unwrap();

    r.advance(1, &mut ()).unwrap();

    let seq = r.sequence();
    let before = r.checkpoint().unwrap();

    use Change::*;
    assert_eq!(r.edit(seq, &[Retire(2)]), Err(Fault::Access));
    assert_eq!(r.edit(seq, &[Disconnect(11), Disconnect(11)]), Err(Fault::Duplicate));
    assert_eq!(r.edit(seq, &[Connect(14)]), Err(Fault::Access));
    assert_eq!(r.checkpoint().unwrap(), before);

    assert_eq!(
        r.edit(
            seq,
            &[
                Connect(14),
                Retire(2),
                Disconnect(11),
                Enter(5),
                Disconnect(12)
            ]
        )
        .unwrap(),
        Visits { roles: 3, links: 3 }
    );

    assert_eq!(r.role_status(3), Ok((true, 0)));
    assert_eq!(r.role_status(2), Ok((false, seq + 1)));
    assert_eq!(r.link_active(11, seq), Ok(true));
    assert_eq!(r.link_active(11, seq + 1), Ok(false));
    assert_eq!(r.edit(seq, &[Disconnect(14)]), Err(Fault::Revision));
    assert_eq!(r.edit(seq + 1, &[Enter(2)]), Err(Fault::Revision));
    assert_eq!(r.edit(seq + 1, &[Connect(11)]), Err(Fault::Revision));

    let mut resumed = Run::restore(&plan, &r.checkpoint().unwrap()).unwrap();

    for run in [&mut r, &mut resumed] {
        run.advance(4, &mut ()).unwrap();
        assert_eq!(run.inbox(1, 1).unwrap().len(), 2);

        let new = run.inbox(2, 3).unwrap();

        assert_eq!(new.len(), 1);
        assert_eq!(new[0].fields.get(0), Some(Value::Money { unit: 0, minor: 90 }));
        assert_eq!(run.changes().len(), 5);
    }

    assert_eq!(r.checkpoint().unwrap(), resumed.checkpoint().unwrap());
}

#[test]
fn exact_reduction_and_failure_leave_the_batch_atomic() {
    let mut s = reports();

    s.network.as_mut().unwrap().definitions[1].input.as_mut().unwrap().mode = Multiplicity::Sum;

    let p = compile_scenario(s.clone()).unwrap();
    let mut r = Run::new(&p).unwrap();

    r.advance(4, &mut ()).unwrap();
    assert_eq!(r.inbox(1, 1).unwrap().len(), 2);

    assert_eq!(
        r.inbox(1, 1).unwrap()[0].fields.get(0),
        Some(Value::Money { unit: 0, minor: 200 })
    );

    s.accounts[0].opening = i64::MAX;

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();

    r.step(1, &mut ()).unwrap();

    let before = r.checkpoint().unwrap();

    assert_eq!(r.step(1, &mut ()).unwrap_err().fault, Fault::Numerical);
    assert_eq!(before, r.checkpoint().unwrap());
}

#[test]
fn dormant_edges_and_all_producer_contracts_are_checked() {
    let invalid = |edit: fn(&mut NetworkIr)| {
        let mut s = reports();

        edit(s.network.as_mut().unwrap());

        compile_scenario(s).unwrap_err().fault
    };

    assert_eq!(invalid(|n| n.links[3].from = 2), Fault::Type);
    assert_eq!(invalid(|n| n.links[0].key = 12), Fault::Duplicate);
    assert_eq!(invalid(|n| n.subsystems[1].parent = Some(3)), Fault::Invariant);

    assert_eq!(
        invalid(|n| n.definitions[1].input.as_mut().unwrap().mode = Multiplicity::One),
        Fault::Conflict
    );

    assert_eq!(
        invalid(|n| {
            n.definitions[1].input.as_mut().unwrap().port.channel = Channel::Request;
            n.definitions[0].output.as_mut().unwrap().port.channel = Channel::Request;
        }),
        Fault::Conflict
    );

    assert_eq!(
        invalid(|n| n.bindings[0].as_mut().unwrap().argument = ReadIr::Balance(1)),
        Fault::Access
    );

    let mut s = reports();

    s.events[0].route = 1;
    s.events[0].fields.push(Value::Money { unit: 0, minor: 0 });
    assert_eq!(compile_scenario(s).unwrap_err().fault, Fault::Conflict);
}

#[test]
fn aggregate_replacement_preserves_pending_reductions_and_future_addresses() {
    let mut s = reports();
    let n = s.network.as_mut().unwrap();

    n.definitions[1].input.as_mut().unwrap().mode = Multiplicity::Sum;
    n.roles.push(Role { key: 6, ..n.roles[0] });
    n.bindings.push(n.bindings[0]);
    n.links[1].from = 5;
    n.responses.push(Response::Constant(Value::Money { unit: 0, minor: 180 }));

    let mut candidate = n.definitions[0];

    candidate.key = 31;
    candidate.output.as_mut().unwrap().policy = 1;
    n.definitions.push(candidate);
    n.roles.push(Role { key: 7, definition: 4, active: false, ..n.roles[0] });
    n.bindings.push(n.bindings[0]);
    n.links.push(Link { key: 15, from: 6, to: 1, active: false });

    let p = compile_scenario(s.clone()).unwrap();
    let mut r = Run::new(&p).unwrap();

    r.advance(1, &mut ()).unwrap();

    let seq = r.sequence();
    let before = r.checkpoint().unwrap();

    assert_eq!(r.replace_population(seq, 1, 2, &[11, 12], &[15]), Err(Fault::Incompatible));
    assert_eq!(r.replace_population(seq, 0, 2, &[11], &[15]), Err(Fault::Incompatible));
    assert_eq!(before, r.checkpoint().unwrap());
    r.replace_population(seq, 0, 2, &[11, 12], &[15]).unwrap();

    let mut restart = Run::restore(&p, &r.checkpoint().unwrap()).unwrap();
    let mut control = Run::restore(&p, &before).unwrap();

    for run in [&mut r, &mut restart, &mut control] {
        run.advance(4, &mut ()).unwrap();

        let data = run.inbox(1, 1).unwrap();

        assert_eq!(data.len(), 2);
        assert_eq!(data[0].fields.get(0), Some(Value::Money { unit: 0, minor: 200 }));
        assert_eq!(data[1].fields.get(0), Some(Value::Money { unit: 0, minor: 180 }));
    }

    assert_eq!(control.inbox(1, 1).unwrap()[1].occurrence, r.inbox(1, 1).unwrap()[1].occurrence);
    assert_eq!(restart.checkpoint().unwrap(), r.checkpoint().unwrap());

    s.network.as_mut().unwrap().bindings[6].as_mut().unwrap().argument = ReadIr::Available(0);

    let incompatible = compile_scenario(s).unwrap();
    let mut other = Run::new(&incompatible).unwrap();

    assert_eq!(other.replace_population(0, 0, 2, &[11, 12], &[15]), Err(Fault::Incompatible));
}

#[test]
fn explicit_lot_conversion_zero_delay_and_replayed_exogenous_series() {
    let mut s = reports();
    let n = s.network.as_mut().unwrap();
    let signal = Port { kind: Kind::Shares(9), channel: Channel::Signal };

    n.definitions[0].output = Some(Output {
        port: signal,
        policy: 1,
        argument: Kind::Int,
        delay: 0,
    });

    n.definitions[1].input = Some(Input { port: signal, mode: Multiplicity::Collect });
    n.responses.push(Response::Lots { units_per_lot: 100 });

    let binding = n.bindings[0].as_mut().unwrap();

    binding.argument = ReadIr::Field(0);
    binding.origin = Origin::Replay { series: 98, vintage: 77 };
    s.routes[0].fields.push(Kind::Int);

    for e in &mut s.events {
        e.fields.push(Value::Int(e.id as i64));
    }

    for i in [1, 3] {
        s.routes[i].fields = vec![signal.kind];
        s.routes[i].validity = Some(1);
    }

    let p = compile_scenario(s.clone()).unwrap();
    let mut run = Run::new(&p).unwrap();

    run.advance(2, &mut ()).unwrap();

    let items = run.inbox(1, 1).unwrap();

    assert_eq!(items[0].at, Time::new(1, 1));
    assert_eq!(items[2].fields.get(0), Some(Value::Shares { asset: 9, units: 200 }));
    s.routes[3].validity = None;
    assert_eq!(compile_scenario(s).unwrap_err().fault, Fault::InvalidTime);
}

#[test]
fn bad_currency_reports_stable_link_and_both_leaf_keys() {
    let mut s = reports();

    s.network.as_mut().unwrap().links[0].to = 3;

    let err = compile_scenario(s).unwrap_err();
    let link = err.link.unwrap();

    assert_eq!((link.key, link.source, link.destination), (11, 1, 4));
}

#[test]
fn removing_contributor_traces_keeps_aggregate_delivery_and_overflow_identical() {
    use millrace::dynamics::Retention;

    let mut s = reports();

    s.network.as_mut().unwrap().definitions[1].input.as_mut().unwrap().mode = Multiplicity::Sum;

    let p = compile_scenario(s.clone()).unwrap();
    let mut reference = Run::new(&p).unwrap();

    reference.advance(4, &mut ()).unwrap();
    s.retention = Retention::Required { archive: vec![1], trace: false };

    let q = compile_scenario(s.clone()).unwrap();
    let mut compact = Run::new(&q).unwrap();

    compact.advance(4, &mut ()).unwrap();
    assert_eq!(reference.balances(), compact.balances());

    for (a, b) in reference.inbox(1, 1).unwrap().iter().zip(compact.inbox(1, 1).unwrap()) {
        assert_eq!(
            (a.id, a.occurrence, a.at, a.fields.get(0)),
            (b.id, b.occurrence, b.at, b.fields.get(0))
        );
    }

    assert_eq!(compact.inbox(1, 1).unwrap().len(), 2);
    s.accounts[0].opening = i64::MAX;

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();

    r.step(1, &mut ()).unwrap();

    let before = r.checkpoint().unwrap();

    assert_eq!(r.step(1, &mut ()).unwrap_err().fault, Fault::Numerical);
    assert_eq!(before, r.checkpoint().unwrap());
}

#[test]
fn zero_delay_feedback_consumes_batches_and_stops_at_the_same_boundary_on_replay() {
    let mut s = reports();

    s.batch_limit = 5;
    s.routes[1].recipient = 0;

    let n = s.network.as_mut().unwrap();

    n.definitions[0].output.as_mut().unwrap().delay = 0;

    n.definitions.push(Definition {
        key: 99,
        input: n.definitions[1].input,
        output: n.definitions[0].output,
    });

    n.roles[1].definition = 4;
    n.roles[1].entity = 0;

    n.bindings[1] = Some(Binding {
        trigger: 1,
        argument: ReadIr::Field(0),
        driver: None,
        origin: Origin::Endogenous,
    });

    n.links[1].from = 1;

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();
    let err = r.advance(1, &mut ()).unwrap_err();

    assert_eq!(err.fault, Fault::Feedback);
    assert_eq!(err.time, Time::new(1, 5));

    let before = r.checkpoint().unwrap();
    let mut restart = Run::restore(&p, &before).unwrap();

    assert_eq!(restart.advance(1, &mut ()).unwrap_err().time, err.time);
    assert_eq!(restart.checkpoint().unwrap(), before);
}
