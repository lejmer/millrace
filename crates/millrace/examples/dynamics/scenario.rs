use millrace::dynamics::{
    Account, ActionIr, CalendarIr, Claim, Date, Delivery, Direction, Dynamics, EffectIr, Guard, Integral, Kind, Method,
    Posting, Process, ReadIr, Resolution, RouteIr, ScenarioIr, Time, Value,
};

pub const DEADLINE: u64 = 16 * 3600;

pub fn delivery(id: u64, route: usize, tick: u64) -> Delivery {
    Delivery {
        id,
        occurrence: id,
        revision: 0,
        route,
        occurred: tick,
        at: Time::new(tick, 0),
        precedence: None,
        fields: Default::default(),
    }
}

pub fn route(name: &str, source: usize, recipient: usize, actions: Vec<ActionIr>) -> RouteIr {
    RouteIr {
        name: name.into(),
        source,
        recipient,
        event: name.into(),
        fields: vec![],
        validity: None,
        ordered: false,
        call: None,
        actions,
    }
}

pub fn sek(amount: i64) -> Value {
    Value::Money { unit: 0, minor: 100 * amount }
}

/// Accounts and actors have the same slots. Claims are single-use.
pub fn funding(delay: u64, batch: u64) -> ScenarioIr {
    let (buyer, fund, lender) = (0, 1, 2);

    let account = |owner, opening: i64| Account {
        owner,
        unit: 0,
        opening: 100 * opening,
        delegates: vec![],
    };

    let pay = |from, amount, posting, notice| {
        EffectIr::Transfer {
            from: ReadIr::Literal(Value::Account(from)),
            to: ReadIr::Literal(Value::Account(fund)),
            amount: ReadIr::Literal(sek(amount)),
            posting,
            priority: None,
            notice,
        }
        .into()
    };

    let mut notice = route("Disclosure", buyer, fund, vec![]);

    notice.fields = vec![Kind::Bool, Kind::Money(0)];

    let routes = vec![
        route(
            "Capacity",
            lender,
            lender,
            vec![EffectIr::Send { route: 1, delay, fields: vec![] }.into()],
        ),
        route(
            "Offer",
            lender,
            fund,
            vec![ActionIr {
                key: 0,
                when: Some(ReadIr::Absent(5)),
                effect: EffectIr::Send { route: 2, delay: 0, fields: vec![] },
            }],
        ),
        route(
            "Request",
            fund,
            lender,
            vec![
                pay(lender, 40, Posting::Advance(1), None),
                EffectIr::Rate {
                    process: 0,
                    value: ReadIr::Literal(Value::Real(0.0)),
                }
                .into(),
            ],
        ),
        route("Deadline", fund, fund, vec![EffectIr::Record(ReadIr::Balance(fund)).into()]),
        route("C7", buyer, buyer, vec![pay(buyer, 50, Posting::Settle(0), Some((5, 60)))]),
        notice,
    ];

    let capacity = Process {
        key: 10,
        jumps: vec![],
        owner: lender,
        initial: 10.0,
        dynamics: Dynamics::Affine { intercept: 10.0 / 60.0, slope: 0.0 },
        method: Method::Linear,
        integral: Integral::Pathwise,
        driver: None,
        tolerance: 1e-8,
        clock: None,
        max_step: 600,
        links: vec![],
        guard: Some(Guard {
            level: 40.0,
            direction: Direction::Rising,
            inclusive: true,
            initially_active: false,
            rearm: false,
            route: 0,
            batch: 0,
        }),
    };

    let accounts = vec![account(buyer, 80), account(fund, 60), account(lender, 100)];

    ScenarioIr {
        market: millrace::market::MarketIr {
            provider: Some(millrace::market::Provider::issue(1, &accounts)),
            ..Default::default()
        },
        revision: 1,
        ticks_per_second: 1,
        start: DEADLINE - 300,
        batch_limit: 32,
        work_limit: 10000,
        actors: vec!["Buyer".into(), "Fund".into(), "Lender".into()],
        accounts,
        claims: vec![
            Claim {
                key: 1,
                from: buyer,
                to: fund,
                amount: 5000,
                loan: false,
            },
            Claim {
                key: 2,
                from: lender,
                to: fund,
                amount: 4000,
                loan: true,
            },
        ],
        routes,
        events: vec![delivery(7, 4, DEADLINE + 60)],
        calendars: vec![CalendarIr {
            route: 3,
            minute: 960,
            batch,
            dates: vec![Date { midnight: 0, offsets: vec![0] }],
            resolution: Resolution::Reject,
        }],
        processes: vec![capacity],
        ..ScenarioIr::default()
    }
}
