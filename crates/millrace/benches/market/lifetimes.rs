//! One recurrent participant and desk. Vary other active mandates and
//! independently vary open principal records on a second desk.
use super::{ALLOCATOR, Region, Run, ScenarioIr, compile_scenario, exchange, measure};
use millrace::dynamics::{Account, Delivery, EffectIr, Kind, ReadIr, Retention, RouteIr, Time, Value};
use millrace::market::{CreditDesk, Endpoint, Mandate, MarketOpIr, Provider};

fn scenario(population: u32, other: u32) -> ScenarioIr {
    let mut s = exchange();

    s.retention = Retention::Required { archive: vec![], trace: false };
    s.work_limit = 1_000_000;
    s.accounts[0].opening = 0;

    for _ in 2..population {
        let owner = s.actors.len() as u32;

        s.actors.push(format!("Participant{owner}"));
        s.accounts.push(Account { owner, unit: 0, opening: 0, delegates: vec![] });
    }

    s.market.provider = Some(Provider::issue(9, &s.accounts));

    let services = &mut s.market.institutions;

    for account in (0..2).chain(5..population + 3) {
        services.mandates.push(Mandate { account, active: true, tickets: None });
    }

    for borrower in [0, 1] {
        services.desks.push(CreditDesk {
            borrower,
            lender: 4,
            ceiling: 5000,
            capacity: if borrower == 0 {
                1
            } else {
                2048
            },
        });
    }

    let money = |minor| Value::Money { unit: 0, minor };

    let route = |name: &str, source, recipient, fields, actions| RouteIr {
        name: name.into(),
        event: name.into(),
        source,
        recipient,
        fields,
        actions,
        ordered: false,
        call: None,
        validity: None,
    };

    for (name, op, source, recipient) in [
        ("Borrow", Endpoint::Borrow(0), 0, 4),
        ("Repay", Endpoint::RepayAvailable(0), 0, 4),
        ("Replace", Endpoint::Replace(0), 0, 0),
        ("Other", Endpoint::Borrow(1), 1, 4),
    ] {
        let mut fields = vec![Kind::Int];

        if source != recipient {
            fields.push(Kind::Money(0));
        }

        s.routes.push(route(
            name,
            source,
            recipient,
            fields,
            vec![EffectIr::Market(MarketOpIr::Invoke { endpoint: op, rank: 0 }).into()],
        ));
    }

    let send = |route, delay, fields| EffectIr::Send { route, delay, fields }.into();
    let g = ReadIr::Generation(0);

    s.routes.push(route(
        "Cycle",
        0,
        0,
        vec![],
        vec![
            send(1, 1, vec![g, ReadIr::Literal(money(1))]),
            send(2, 2, vec![g, ReadIr::Literal(money(0))]),
            send(3, 3, vec![g]),
            send(5, 4, vec![]),
        ],
    ));

    for id in 0..=u64::from(other) {
        let start = id == u64::from(other);

        s.events.push(Delivery {
            id,
            route: if start {
                5
            } else {
                4
            },
            at: Time::new(id, 0),
            occurred: id,
            occurrence: id,
            revision: 1,
            fields: if start {
                Default::default()
            } else {
                [Value::Int(1), money(1)].into_iter().collect()
            },
            precedence: None,
        });
    }

    s
}

pub(super) fn measure_lifetimes() {
    for (population, other) in [(2, 0), (10000, 0), (2, 1024)] {
        let s = scenario(population, other);
        let tag = |phase: &str| format!("life_{population}_{other}_{phase}");
        let p = measure(&tag("compile"), 0, || compile_scenario(s).unwrap());

        for n in [1, 100, 10_000] {
            let all = Region::new(ALLOCATOR);
            let mut r = measure(&tag("new"), n, || Run::new(&p).unwrap());
            let start = u64::from(other) + 5;

            r.advance(start, &mut ()).unwrap();

            let end = start + 4 * n;
            let name = tag("run");

            measure(&name, n, || r.advance(end, &mut ()).unwrap());

            let stats = all.change();
            let live = stats.bytes_allocated as i64 - stats.bytes_deallocated as i64;
            let reg = r.market().registers.as_ref().unwrap();

            assert_eq!(reg.members.len(), population as usize);
            assert_eq!(reg.lines[1].loans.len(), other as usize);
            assert_eq!(reg.members[0].generation, n as i64 + 2);
            assert_eq!(reg.lines[0].issued, n as i64 + 2);
            assert_eq!(reg.lines[0].outstanding, 1);
            assert_eq!(r.balances()[0], 1);
            assert!(r.resources().valid(&p, r.balances(), r.posted()));

            let cut = measure(&tag("save"), n, || r.checkpoint().unwrap());

            println!("{},{n},0,0,0,{},{live}", tag("cut"), cut.len());

            let mut replay = measure(&tag("restore"), n, || Run::restore(&p, &cut).unwrap());

            for run in [&mut r, &mut replay] {
                run.advance(end + 4, &mut ()).unwrap();
            }

            assert_eq!(r.checkpoint().unwrap(), replay.checkpoint().unwrap());
        }
    }
}
