//! One good, paid labour and a credit-dependent distribution fund.
//! Actor and account slots coincide. Positions have their own domain.
use millrace::dynamics::{
    Account, ActionIr, CancellationRule, Claim, Coupling, Delivery, Driver, EffectIr, Kind, Law, Posting, ReadIr,
    RouteIr, ScenarioIr, Time, Value,
};
use millrace::market::{
    Instrument, MarketIr, MarketOpIr as Op, Netting, Position, Provider, ResourceChange, Side, Ticket, Venue,
};
use millrace::network::{
    Band, Binding, Channel, Definition, Input, Link, Multiplicity, NetworkIr, Origin, Output, Port, Response, Role,
    Subsystem,
};

const FUND: u32 = 0;
const FIRM: u32 = 1;
const HOME: u32 = 2;
const VENUE: u32 = 3;
const BANK: u32 = 4;
const FOREIGN: u32 = 5;
const GOOD: u32 = 1;
const LABOUR: u32 = 2;

pub fn detailed() -> Response {
    Response::Population((1..=6).map(|i| Band { key: i, minimum: i as i64 * 101, units: 1 }).collect())
}

pub fn coarse() -> Response {
    Response::Threshold { minimum: 606, below: goods(2), otherwise: goods(6) }
}

pub fn stochastic() -> Response {
    Response::Lottery {
        probability: 0.5,
        success: goods(2),
        failure: goods(1),
    }
}

fn goods(units: i64) -> Value {
    Value::Shares { asset: GOOD, units }
}

fn money(minor: i64) -> Value {
    Value::Money { unit: 0, minor }
}

fn route(
    s: &mut ScenarioIr,
    actor: u32,
    name: &str,
    tick: Option<u64>,
    field: Option<Kind>,
    actions: Vec<ActionIr>,
) -> u32 {
    let index = s.routes.len() as u32;

    s.routes.push(RouteIr {
        name: name.into(),
        source: actor,
        recipient: actor,
        event: name.into(),
        fields: field.into_iter().collect(),
        validity: None,
        ordered: false,
        call: None,
        actions,
    });

    if let Some(tick) = tick {
        s.events.push(Delivery {
            id: index as u64,
            occurrence: index as u64,
            revision: 0,
            route: index,
            occurred: tick,
            at: Time::new(tick, 0),
            precedence: None,
            fields: Default::default(),
        });
    }

    index
}

fn pay(from: u32, to: u32, n: i64, posting: Posting) -> EffectIr {
    EffectIr::Transfer {
        from: ReadIr::Literal(Value::Account(from)),
        to: ReadIr::Literal(Value::Account(to)),
        amount: ReadIr::Literal(money(n)),
        posting,
        priority: None,
        notice: None,
    }
}

fn market(op: Op) -> ActionIr {
    EffectIr::Market(op).into()
}

fn markets(accounts: &[Account]) -> MarketIr {
    let instrument = |asset, issuer| Instrument {
        asset,
        issuer,
        unit: 0,
        increment: 1,
        multiplier: 1,
        mark: 0,
        price_feed: None,
    };

    let position = |instrument, account, opening| Position {
        instrument,
        account,
        opening,
        fill: None,
        report: None,
    };

    MarketIr {
        provider: Some(Provider::issue(41, accounts)),
        instruments: vec![instrument(GOOD, FIRM), instrument(LABOUR, HOME)],
        positions: vec![
            position(0, FUND, 0),
            position(0, FIRM, 0),
            position(0, HOME, 0),
            position(0, FOREIGN, 3),
            position(1, HOME, 2),
            position(1, FIRM, 0),
        ],
        venues: vec![Venue {
            operator: VENUE,
            instrument: 0,
            fee_account: VENUE,
            fee_per_lot: 1,
            collateral_per_lot: 10,
            tick: 1,
            lot: 1,
            sessions: vec![(0, 20)],
            tie: CancellationRule::RejectTie,
            clearing_route: 0,
            settlement_delay: 2,
            disclosure_delay: 1,
            netting: Netting::Gross,
            auction: None,
        }],
        tickets: vec![
            Ticket { key: 91, position: 0, venue: 0, side: Side::Buy },
            Ticket { key: 92, position: 1, venue: 0, side: Side::Sell },
        ],
        ..Default::default()
    }
}

fn request(n: &mut NetworkIr, s: &ScenarioIr, binding: Binding, target: u32, argument: Kind, response: Response) {
    let actor = s.routes[target as usize].recipient;

    let port = Port {
        kind: s.routes[target as usize].fields[0],
        channel: Channel::Request,
    };

    let policy = n.responses.len() as u32;

    n.responses.push(response);

    let from = n.roles.len() as u32;

    for inbox in [None, Some(target)] {
        let key = n.roles.len() as u64 + 1;
        let definition = n.definitions.len() as u32;

        n.definitions.push(Definition {
            key,
            input: inbox.map(|_| Input { port, mode: Multiplicity::One }),
            output: inbox.is_none().then_some(Output { port, argument, policy, delay: 1 }),
        });

        n.roles.push(Role {
            key,
            definition,
            entity: actor,
            subsystem: 1 + policy,
            inbox,
            active: true,
        });

        n.bindings.push(inbox.is_none().then_some(binding));
    }

    n.links.push(Link {
        key: 100 + u64::from(policy),
        from,
        to: from + 1,
        active: true,
    });
}

pub fn economy(liquidity: i64, demand: Response) -> ScenarioIr {
    let accounts: Vec<_> = [210, 60, 0, 0, 1000, 0]
        .into_iter()
        .enumerate()
        .map(|(i, opening)| Account {
            owner: i as u32,
            unit: 0,
            opening,
            delegates: vec![],
        })
        .collect();

    let mut s = ScenarioIr {
        actors: [
            "Fund",
            "Factory",
            "Household",
            "Exchange",
            "Bank",
            "Foreign",
        ]
        .map(String::from)
        .into(),
        market: markets(&accounts),
        accounts,
        claims: vec![Claim {
            key: 1001,
            from: BANK,
            to: FUND,
            loan: true,
            amount: 400,
        }],
        drivers: vec![Driver {
            name: "Demand".into(),
            key: 33,
            scope: 1,
            version: 1,
            owner: FUND,
            law: Law::UniformOpen { lower: 0., upper: 1. },
            coupling: Coupling::Independent,
        }],
        ticks_per_second: 1,
        batch_limit: 16,
        work_limit: 1000,
        revision: 1,
        ..Default::default()
    };

    route(&mut s, VENUE, "Clear", None, None, vec![market(Op::Clear { venue: 0 })]);

    // The intervention changes one dated lending envelope, never a balance.
    let budget = route(
        &mut s,
        BANK,
        "Envelope",
        Some(0),
        Some(Kind::Money(0)),
        vec![EffectIr::Record(ReadIr::Field(0)).into()],
    );

    s.events.last_mut().unwrap().fields.push(money(liquidity));

    let credit = route(
        &mut s,
        BANK,
        "Credit",
        None,
        Some(Kind::Bool),
        vec![ActionIr {
            key: 1,
            when: Some(ReadIr::Field(0)),
            effect: pay(BANK, FUND, 400, Posting::Advance(0)),
        }],
    );

    let hours = ReadIr::Literal(Value::Shares { asset: LABOUR, units: 2 });

    route(
        &mut s,
        HOME,
        "Work",
        Some(1),
        None,
        vec![market(Op::Move { from: 4, to: 5, quantity: hours })],
    );

    route(
        &mut s,
        FOREIGN,
        "Import",
        Some(1),
        None,
        vec![market(Op::Move {
            from: 3,
            to: 1,
            quantity: ReadIr::Literal(goods(2)),
        })],
    );

    let work = route(
        &mut s,
        FIRM,
        "UseHours",
        Some(2),
        None,
        vec![market(Op::Supply {
            position: 5,
            change: ResourceChange::Retire,
            quantity: ReadIr::Inventory(5),
        })],
    );

    let produce = route(
        &mut s,
        FIRM,
        "Produce",
        None,
        Some(Kind::Shares(GOOD)),
        vec![
            market(Op::Supply {
                position: 1,
                change: ResourceChange::Issue,
                quantity: ReadIr::Field(0),
            }),
            pay(FIRM, HOME, 60, Posting::Payment).into(),
        ],
    );

    route(
        &mut s,
        FIRM,
        "Export",
        Some(4),
        None,
        vec![market(Op::Move {
            from: 1,
            to: 3,
            quantity: ReadIr::Literal(goods(1)),
        })],
    );

    let limit = ReadIr::Literal(Value::Price { asset: GOOD, unit: 0, minor: 100 });

    route(
        &mut s,
        FIRM,
        "Offer",
        Some(5),
        None,
        vec![market(Op::Place {
            ticket: 1,
            rank: 0,
            limit,
            quantity: ReadIr::Inventory(1),
        })],
    );

    let resources = route(
        &mut s,
        FUND,
        "Demand",
        Some(6),
        None,
        vec![EffectIr::Record(ReadIr::Available(FUND)).into()],
    );

    let bid = route(
        &mut s,
        FUND,
        "Bid",
        None,
        Some(Kind::Shares(GOOD)),
        vec![market(Op::Place {
            ticket: 0,
            rank: 0,
            limit,
            quantity: ReadIr::Field(0),
        })],
    );

    route(
        &mut s,
        FUND,
        "Distribute",
        Some(10),
        None,
        vec![market(Op::Move {
            from: 0,
            to: 2,
            quantity: ReadIr::Inventory(0),
        })],
    );

    route(
        &mut s,
        HOME,
        "Consume",
        Some(11),
        None,
        vec![market(Op::Supply {
            position: 2,
            change: ResourceChange::Retire,
            quantity: ReadIr::Inventory(2),
        })],
    );

    let mut n = NetworkIr {
        subsystems: vec![
            Subsystem { key: 1, parent: None },
            Subsystem { key: 2, parent: Some(0) },
            Subsystem { key: 3, parent: Some(0) },
            Subsystem { key: 4, parent: Some(0) },
        ],
        ..Default::default()
    };

    request(
        &mut n,
        &s,
        Binding {
            trigger: budget,
            argument: ReadIr::Field(0),
            driver: None,
            origin: Origin::External { source: 1 },
        },
        credit,
        Kind::Money(0),
        Response::Threshold {
            minimum: 400,
            below: Value::Bool(false),
            otherwise: Value::Bool(true),
        },
    );

    request(
        &mut n,
        &s,
        Binding {
            trigger: work,
            argument: ReadIr::Inventory(5),
            driver: None,
            origin: Origin::Endogenous,
        },
        produce,
        Kind::Shares(LABOUR),
        Response::Production { units_per_input: 3 },
    );

    request(
        &mut n,
        &s,
        Binding {
            trigger: resources,
            argument: ReadIr::Available(FUND),
            driver: Some(0),
            origin: Origin::Endogenous,
        },
        bid,
        Kind::Money(0),
        demand,
    );

    s.network = Some(Box::new(n));

    s
}
