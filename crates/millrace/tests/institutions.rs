#[path = "../examples/markets/scenario.rs"]
#[allow(dead_code)]
mod scenario;

use millrace::dynamics::{
    Delivery, EffectIr, Fault, ReadIr, Retention, RouteIr, Run, ScenarioIr, Time, Value, compile_scenario,
};
use millrace::market::{CreditDesk, Decision, Endpoint as E, Mandate, MarketOpIr, OrderBook, Status};

fn cash(minor: i64) -> Value {
    Value::Money { unit: 0, minor }
}

fn price(minor: i64) -> Value {
    Value::Price { unit: 0, asset: 1, minor }
}

fn shares(units: i64) -> Value {
    Value::Shares { asset: 1, units }
}

fn call(s: &mut ScenarioIr, tick: u64, e: E, generation: i64, args: &[Value]) {
    let i = e.index();

    let (source, recipient) = match e {
        E::Borrow(_) | E::RepayAvailable(_) | E::Refinance(_) => (0, 4),
        E::Default(_) | E::Recover(_) | E::WriteOff(_) => (4, 4),
        E::Ioc(_) | E::ReplacePair(_) => (i, 3),
        _ => (i, i),
    };

    let route = s.routes.len() as u32;
    let id = u64::from(route);
    let name = format!("Request{route}");

    let fields = std::iter::once(Value::Int(generation))
        .chain(args.iter().copied())
        .collect::<Vec<_>>();

    s.routes.push(RouteIr {
        name: name.clone(),
        event: name,
        source,
        recipient,
        ordered: false,
        validity: None,
        call: None,
        fields: fields.iter().map(|x| x.kind(&s.accounts).unwrap()).collect(),
        actions: vec![EffectIr::Market(MarketOpIr::Invoke { endpoint: e, rank: 0 }).into()],
    });

    s.events.push(Delivery {
        id,
        route,
        at: Time::new(tick, 0),
        occurred: tick,
        occurrence: id,
        revision: 1,
        fields: fields.into_iter().collect(),
        precedence: None,
    });
}

fn credit(capacity: u32) -> ScenarioIr {
    let mut s = scenario::exchange();

    s.accounts[0].opening = 0;

    s.market
        .institutions
        .mandates
        .push(Mandate { account: 0, active: true, tickets: None });

    s.market
        .institutions
        .desks
        .push(CreditDesk { borrower: 0, lender: 4, ceiling: 1000, capacity });

    s
}

#[test]
fn refinancing_reuses_storage_and_recovery_is_pinned_to_original_borrower() {
    let mut s = credit(1);

    call(&mut s, 1, E::Borrow(0), 1, &[cash(800)]);
    call(&mut s, 2, E::Refinance(0), 1, &[Value::Int(1)]);
    call(&mut s, 3, E::Replace(0), 1, &[]);
    call(&mut s, 4, E::RepayAvailable(0), 2, &[cash(0)]);
    call(&mut s, 5, E::RepayAvailable(0), 1, &[cash(0)]);
    call(&mut s, 6, E::Default(0), 1, &[Value::Int(1)]);
    call(&mut s, 7, E::Default(0), 1, &[Value::Int(2)]);
    call(&mut s, 8, E::Recover(0), 2, &[Value::Int(2), cash(100)]);
    call(&mut s, 9, E::Recover(0), 1, &[Value::Int(2), cash(500)]);
    call(&mut s, 10, E::WriteOff(0), 1, &[Value::Int(2)]);
    call(&mut s, 11, E::Borrow(0), 2, &[cash(600)]);
    call(&mut s, 12, E::Exit(0), 2, &[]);
    call(&mut s, 13, E::Borrow(0), 2, &[cash(100)]);
    call(&mut s, 14, E::Enter(0), 2, &[]);

    let plan = compile_scenario(s).unwrap();
    let mut run = Run::new(&plan).unwrap();

    run.advance(8, &mut ()).unwrap();

    let line = &run.market().registers.as_ref().unwrap().lines[0];

    assert_eq!((line.issued, line.outstanding, line.loans.len()), (2, 800, 1));
    assert!(line.loans[0].defaulted);

    let mut replay = Run::restore(&plan, &run.checkpoint().unwrap()).unwrap();

    for tick in 9..=14 {
        run.advance(tick, &mut ()).unwrap();
        replay.advance(tick, &mut ()).unwrap();
        assert_eq!(run.checkpoint().unwrap(), replay.checkpoint().unwrap());
        assert!(run.market().valid(&plan.market, run.resources()));
        assert!(run.resources().valid(&plan, run.balances(), run.posted()));
    }

    let reg = run.market().registers.as_ref().unwrap();

    assert_eq!(reg.members[0].generation, 3);
    assert_eq!(reg.lines[0].loans[0].generation, 2);
    assert_eq!(reg.lines[0].issued, 3);
    assert_eq!(reg.lines[0].outstanding, 600);
    assert_eq!(run.balances()[0], 900);

    let refusals = run
        .market()
        .events
        .iter()
        .filter_map(|e| match e.decision {
            Decision::Institution(r) if !r.accepted => Some(e.at.tick),
            _ => None,
        })
        .collect::<Vec<_>>();

    assert_eq!(refusals, [4, 5, 6, 8, 13]);
}

#[test]
fn capacity_and_host_veto_are_atomic_and_payments_are_fifo() {
    for capacity in [1, 2] {
        let mut s = credit(capacity);

        call(&mut s, 1, E::Borrow(0), 1, &[cash(300)]);
        call(&mut s, 2, E::Borrow(0), 1, &[cash(400)]);
        call(&mut s, 3, E::RepayAvailable(0), 1, &[cash(150)]);

        let plan = compile_scenario(s).unwrap();
        let mut run = Run::new(&plan).unwrap();

        run.advance(1, &mut ()).unwrap();
        run.step(2, &mut ()).unwrap(); // Commit the time prefix only.

        let first = run.checkpoint().unwrap();

        if capacity == 1 {
            assert_eq!(run.advance(2, &mut ()).unwrap_err().fault, Fault::Exhausted);
            assert_eq!(run.checkpoint().unwrap(), first);
            continue;
        }

        run.advance(2, &mut ()).unwrap();
        run.step(3, &mut ()).unwrap();

        let cut = run.checkpoint().unwrap();

        run.try_step(3, &mut (), |_| Err(Fault::Late)).unwrap_err();
        assert_eq!(run.checkpoint().unwrap(), cut);
        run.advance(3, &mut ()).unwrap();

        let line = &run.market().registers.as_ref().unwrap().lines[0];

        assert_eq!((line.loans.len(), line.loans[0].serial, line.loans[0].principal), (1, 2, 150));
        assert_eq!(run.balances()[0], 150);
    }
}

fn book(delay: u64) -> ScenarioIr {
    let mut s = scenario::exchange();

    s.ticks_per_second = 1_000_000;
    s.accounts[0].opening = 500_000;
    s.accounts[1].opening = 1_000_000;
    s.market.positions[1].opening = 100;

    let v = &mut s.market.venues[0];

    v.sessions = vec![(0, 10_000)];
    v.fee_per_lot = 0;
    v.collateral_per_lot = 0;
    v.settlement_delay = delay;
    s.market.tickets.remove(2);

    s.market.institutions.mandates = vec![
        Mandate { account: 0, active: true, tickets: Some([0, 3]) },
        Mandate { account: 1, active: true, tickets: Some([2, 1]) },
    ];

    let mut tape = Vec::new();

    for (actor, latency) in [50, 200, 500, 1000].into_iter().enumerate() {
        let route = s.routes.len() as u32;

        tape.push((route, latency));

        s.routes.push(RouteIr {
            name: format!("Tape{actor}"),
            event: "Trade".into(),
            source: 3,
            recipient: actor as u32,
            fields: vec![
                millrace::dynamics::Kind::Int,
                price(1).kind(&[]).unwrap(),
                shares(1).kind(&[]).unwrap(),
            ],
            ordered: true,
            call: None,
            validity: None,
            actions: vec![EffectIr::Record(ReadIr::Field(1)).into()],
        });
    }

    s.market.institutions.books.push(OrderBook { venue: 0, lottery: 42, tape });
    call(&mut s, 1, E::ReplacePair(1), 1, &[price(9998), price(10002), shares(100)]);

    s
}

fn buy(s: &mut ScenarioIr, t: u64, quantity: i64, limit: i64) {
    call(s, t, E::Ioc(0), 1, &[Value::Bool(true), shares(quantity), price(limit)]);
}

#[test]
fn immediate_exchange_atomic_pair_and_public_delivery() {
    let mut s = book(0);

    call(&mut s, 2, E::ReplacePair(1), 1, &[price(9999), price(10001), shares(101)]);
    buy(&mut s, 3, 200, 10002);
    buy(&mut s, 4, 3, 10001);
    buy(&mut s, 5, 3, 10002);

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();

    r.advance(1, &mut ()).unwrap();

    let priority = r.market().book.orders[1].priority;

    r.advance(4, &mut ()).unwrap();
    assert_eq!(r.market().trade_count(), 0);
    assert_eq!(r.market().book.orders[1].priority, priority);
    assert_eq!(r.resources().locked, [0, 999800, 0, 0, 0]);
    r.advance(5, &mut ()).unwrap();

    assert_eq!(r.market().registers.as_ref().unwrap().volume, [3]);

    let t = r.trade(0).unwrap().unwrap();

    assert_eq!((t.price, t.quantity, t.amount, t.settled), (10002, 3, 30006, Some(t.filled)));
    assert_eq!(r.balances()[..2], [469994, 1030006]);
    assert_eq!(r.resources().positions[1].units, 97);
    assert_eq!(r.resources().locked[0], 0);
    assert!(r.market().valid(&p.market, r.resources()));

    for (actor, delay) in [50, 200, 500, 1000].into_iter().enumerate() {
        let observer = actor as u32;

        r.advance(4 + delay, &mut ()).unwrap();
        assert!(r.inbox(observer, observer + 1).unwrap().is_empty());
        r.advance(5 + delay, &mut ()).unwrap();
        assert_eq!(r.inbox(observer, observer + 1).unwrap()[0].fields.get(1), Some(price(10002)));
    }
}

#[test]
fn exit_revokes_orders_and_keeps_clearing_authority() {
    for delay in [0, 20] {
        let mut s = book(delay);

        buy(&mut s, 2, 3, 10005);
        call(&mut s, 3, E::Replace(1), 1, &[]);
        call(&mut s, 4, E::Exit(0), 1, &[]);
        call(&mut s, 5, E::ReplacePair(1), 1, &[price(9998), price(10002), shares(10)]);
        s.retention = Retention::Required { archive: vec![], trace: false };

        let p = compile_scenario(s).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("archive");
        let mut r = Run::new(&p).unwrap();

        r.archive_trades(&root).unwrap();
        r.advance(5, &mut ()).unwrap();
        assert_eq!(r.market().book.orders[1].status, Status::Cancelled);
        assert_eq!(r.resources().locked[1], 0);

        assert_eq!(
            r.resources().locked[0],
            if delay == 0 {
                0
            } else {
                30006
            }
        );

        let cut = r.checkpoint().unwrap();

        drop(r);

        let mut restored = Run::restore_archived(&p, &cut, &root).unwrap();

        restored.advance(1100, &mut ()).unwrap();
        assert_eq!(restored.balances()[..2], [469994, 1030006]);
        assert_eq!(restored.market().resident_count(), 0);
        assert_eq!(restored.trades().unwrap().count(), 1);
    }
}

#[test]
fn service_rights_and_units_are_validated_even_on_dormant_routes() {
    let mut s = credit(1);

    call(&mut s, 1, E::Borrow(0), 1, &[cash(10)]);
    s.events.clear();
    s.routes[1].source = 1;
    assert_eq!(compile_scenario(s.clone()).unwrap_err().fault, Fault::Access);
    s.routes[1].source = 0;
    s.routes[1].fields[1] = millrace::dynamics::Kind::Money(1);
    assert_eq!(compile_scenario(s).unwrap_err().fault, Fault::Type);

    let mut s = book(0);

    scenario::instruction(&mut s, 2, 1, scenario::order(1, 0, 1, 10));
    assert_eq!(compile_scenario(s).unwrap_err().fault, Fault::Access);

    let mut s = book(0);
    let duplicate = s.routes[5].actions[0].clone();

    s.routes[5].actions.push(duplicate);
    assert_eq!(compile_scenario(s).unwrap_err().fault, Fault::Duplicate);
}

#[test]
fn seeded_priority_survives_queue_permutation_and_a_failed_attempt() {
    let mut s = book(0);

    buy(&mut s, 2, 1, 10002);
    buy(&mut s, 2, 2, 10002);

    let mut outcomes = std::collections::BTreeSet::new();

    for seed in 0..16 {
        s.realisation.seed = seed;

        let p = compile_scenario(s.clone()).unwrap();
        let mut r = Run::new(&p).unwrap();

        r.advance(1, &mut ()).unwrap();
        r.step(2, &mut ()).unwrap();

        let cut = r.checkpoint().unwrap();

        r.try_step(2, &mut (), |_| Err(Fault::Late)).unwrap_err();
        assert_eq!(r.checkpoint().unwrap(), cut);
        r.advance(52, &mut ()).unwrap();

        let tape = r.inbox(0, 1).unwrap();

        assert_eq!(tape.len(), 2);
        assert!(tape[0].precedence < tape[1].precedence);

        let mut reversed = s.clone();

        reversed.events.reverse();

        let other = compile_scenario(reversed).unwrap();
        let mut independent = Run::new(&other).unwrap();

        independent.advance(52, &mut ()).unwrap();
        assert_eq!(independent.market().events, r.market().events);
        outcomes.insert(r.market().trades[0].quantity);
    }

    assert_eq!(outcomes.len(), 2);
}

#[test]
fn repeated_insolvency_and_new_credit_reconcile_the_write_off() {
    let mut s = credit(1);

    for serial in 1..=4 {
        let start = serial as u64 * 10;

        call(&mut s, start, E::Borrow(0), 1, &[cash(400)]);

        scenario::action(
            &mut s,
            start + 1,
            0,
            EffectIr::Transfer {
                from: ReadIr::Literal(Value::Account(0)),
                to: ReadIr::Literal(Value::Account(2)),
                amount: ReadIr::Literal(cash(300)),
                posting: millrace::dynamics::Posting::Payment,
                priority: None,
                notice: None,
            }
            .into(),
        );

        call(&mut s, start + 2, E::Default(0), 1, &[Value::Int(serial)]);
        call(&mut s, start + 3, E::Recover(0), 1, &[Value::Int(serial), cash(400)]);
        call(&mut s, start + 4, E::Recover(0), 1, &[Value::Int(serial), cash(100)]);
        call(&mut s, start + 5, E::WriteOff(0), 1, &[Value::Int(serial)]);
    }

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();

    for serial in 1..=4 {
        r.advance(serial * 10 + 3, &mut ()).unwrap();

        let line = &r.market().registers.as_ref().unwrap().lines[0];

        assert_eq!((line.outstanding, line.issued), (400, serial as i64));
        r.advance(serial * 10 + 5, &mut ()).unwrap();
        assert_eq!(r.market().registers.as_ref().unwrap().lines[0].outstanding, 0);
        assert_eq!(r.balances()[4], 10000 - 300 * serial as i64);
        assert_eq!(r.balances()[2], 300 * serial as i64);
    }
}

#[test]
fn rollover_closes_one_claim_and_opens_one_without_changing_cash() {
    let mut s = credit(1);

    call(&mut s, 1, E::Borrow(0), 1, &[cash(300)]);
    call(&mut s, 2, E::Refinance(0), 1, &[Value::Int(1)]);

    for serial in 2..=128 {
        let mut next = s.events[1].clone();

        next.id = serial + 1;
        next.occurrence = serial + 1;
        next.at = Time::new(serial + 1, 0);
        next.occurred = serial + 1;
        next.fields = [Value::Int(1), Value::Int(serial as i64)].into_iter().collect();
        s.events.push(next);
    }

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();

    for serial in 1..=129 {
        r.advance(serial, &mut ()).unwrap();

        let line = &r.market().registers.as_ref().unwrap().lines[0];

        assert_eq!(line.loans.len(), 1);
        assert_eq!(line.loans[0].serial, serial as i64);
        assert_eq!(line.outstanding, 300);
        assert_eq!((r.balances()[0], r.balances()[4]), (300, 9700));
    }
}

#[test]
fn replacing_a_pair_reuses_its_own_reservations_then_loss_of_authority_cancels_both() {
    let mut s = book(5);

    call(&mut s, 2, E::ReplacePair(1), 1, &[price(9999), price(10001), shares(100)]);
    call(&mut s, 3, E::Exit(1), 1, &[]);
    buy(&mut s, 3, 1, 10002);

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();

    r.advance(2, &mut ()).unwrap();
    assert_eq!(r.resources().locked[1], 999900);
    assert_eq!(r.market().book.orders[1].price, 10001);
    r.advance(3, &mut ()).unwrap();
    assert_eq!(r.market().trade_count(), 0);
    assert_eq!(r.resources().locked[1], 0);
    assert_eq!(r.resources().positions[1].offered, 0);
}

#[test]
fn closing_population_counts_entry_and_exit_within_the_period() {
    use millrace::{
        dynamics::{Commit, Progress},
        series::Plan,
    };

    let mut s = credit(1);

    s.market.institutions.mandates[0].active = false;
    call(&mut s, 6, E::Enter(0), 0, &[]);
    call(&mut s, 7, E::Borrow(0), 1, &[cash(10)]);
    call(&mut s, 11, E::Exit(0), 1, &[]);

    let p = compile_scenario(s).unwrap();

    let spec = serde_json::from_str(
        r#"{"arm":"run","period":5,"requests":[
            {"name":"cash","source":{"ActiveDistribution":{"first":0,"count":1}}}
        ]}"#,
    )
    .unwrap();

    let grid = Plan::bind(&p, spec).unwrap();
    let mut r = Run::new(&p).unwrap();
    let mut c = Commit::new(false);
    let mut reader = grid.stream(&r, false).unwrap();
    let mut seen = vec![];

    loop {
        let progress = r.step_into(16, &mut (), &mut c).unwrap();

        reader
            .observe(&r, progress, &c, &mut |s| {
                seen.push((s.close, s.value, s.frequency));

                Ok::<_, ()>(())
            })
            .unwrap();

        if progress == Progress::Complete {
            break;
        }
    }

    assert_eq!(
        seen,
        [
            (4, None, Some(0)),
            (9, Some(cash(10)), Some(1)),
            (14, None, Some(0))
        ]
    );

    assert_eq!(reader.coverage().covered_until, 17);
}
