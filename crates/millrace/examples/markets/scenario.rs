use millrace::dynamics::{
    Account, ActionIr, CancellationRule, Delivery, EffectIr, Kind, ReadIr, RouteIr, ScenarioIr, Time, Value,
};
use millrace::market::{
    Constraint, Instrument, JointProblem, MarketIr, MarketOpIr as Op, Netting, Position, Provider, Relation, Selection,
    Side, Ticket, Unknown, Venue,
};

pub fn shares(units: i64) -> ReadIr {
    ReadIr::Literal(Value::Shares { asset: 1, units })
}

pub fn price(minor: i64) -> ReadIr {
    ReadIr::Literal(Value::Price { asset: 1, unit: 0, minor })
}

pub fn order(ticket: u32, rank: u32, n: i64, limit: i64) -> Op {
    Op::Place {
        ticket,
        rank,
        quantity: shares(n),
        limit: price(limit),
    }
}

pub fn instruction(s: &mut ScenarioIr, tick: u64, actor: u32, op: Op) {
    action(s, tick, actor, EffectIr::Market(op).into());
}

pub fn action(s: &mut ScenarioIr, tick: u64, actor: u32, action: ActionIr) {
    let route = s.routes.len() as u32;
    let id = route as u64;
    let name = format!("Instruction{route}");

    s.routes.push(RouteIr {
        name: name.clone(),
        event: name,
        source: actor,
        recipient: actor,
        fields: vec![],
        validity: None,
        ordered: false,
        call: None,
        actions: vec![action],
    });

    s.events.push(Delivery {
        id,
        route,
        at: Time::new(tick, 0),
        occurred: tick,
        occurrence: id,
        revision: 1,
        fields: Default::default(),
        precedence: None,
    });
}

pub fn system() -> JointProblem {
    let variable = |name: &str, unit, upper| Unknown {
        name: name.into(),
        unit,
        lower: i64::from(matches!(unit, Kind::Price { .. })),
        upper,
        step: 1,
    };

    let slope = || millrace::market::CoefficientUnit {
        variable: 0,
        numerator: Kind::Shares(1),
        denominator: Kind::Price { unit: 0, asset: 1 },
    };

    JointProblem {
        owner: 3,
        variables: vec![
            variable("price", Kind::Price { unit: 0, asset: 1 }, 120),
            variable("volume", Kind::Shares(1), 20),
        ],
        constraints: vec![
            Constraint {
                unit: Kind::Shares(1),
                coefficient_units: vec![slope()],
                terms: vec![(0, 2), (1, 1)],
                relation: Relation::Equal,
                rhs: 200,
            },
            Constraint {
                unit: Kind::Shares(1),
                coefficient_units: vec![slope()],
                terms: vec![(0, -2), (1, 1)],
                relation: Relation::Equal,
                rhs: -188,
            },
            Constraint {
                unit: Kind::Shares(1),
                coefficient_units: vec![],
                terms: vec![(1, 1)],
                relation: Relation::AtLeast,
                rhs: 0,
            },
        ],
        selection: Selection::Unique,
        budget: 1000,
        fallback: None,
    }
}

pub fn exchange() -> ScenarioIr {
    let accounts: Vec<_> = [10_000, 0, 0, 0, 10_000]
        .into_iter()
        .enumerate()
        .map(|(i, opening)| Account {
            owner: i as u32,
            unit: 0,
            opening,
            delegates: vec![],
        })
        .collect();

    let position = |account, opening| Position {
        instrument: 0,
        account,
        opening,
        fill: None,
        report: None,
    };

    let ticket = |position, side| Ticket {
        key: 2 * u64::from(position) + u64::from(side == Side::Sell),
        position,
        side,
        venue: 0,
    };

    let market = MarketIr {
        provider: Some(Provider::issue(9, &accounts)),
        instruments: vec![Instrument {
            asset: 1,
            unit: 0,
            mark: 90,
            increment: 1,
            multiplier: 1,
            issuer: 3,
            price_feed: None,
        }],
        positions: vec![position(0, 0), position(1, 10), position(2, 10)],
        venues: vec![Venue {
            operator: 3,
            instrument: 0,
            fee_account: 3,
            fee_per_lot: 1,
            collateral_per_lot: 10,
            tick: 1,
            lot: 1,
            sessions: vec![(0, 100)],
            tie: CancellationRule::RejectTie,
            clearing_route: 0,
            settlement_delay: 2,
            disclosure_delay: 1,
            netting: Netting::Gross,
            auction: None,
        }],
        tickets: vec![
            ticket(0, Side::Buy),
            ticket(1, Side::Sell),
            ticket(2, Side::Sell),
            ticket(1, Side::Buy),
            ticket(0, Side::Sell),
        ],
        ..Default::default()
    };

    ScenarioIr {
        market,
        accounts,
        actors: ["Fund", "First", "Second", "Exchange", "Bank"].map(String::from).into(),
        revision: 1,
        ticks_per_second: 1,
        batch_limit: 32,
        work_limit: 1000,
        routes: vec![RouteIr {
            name: "Clear".into(),
            event: "Clear".into(),
            source: 3,
            recipient: 3,
            fields: vec![],
            validity: None,
            ordered: false,
            call: None,
            actions: vec![EffectIr::Market(Op::Clear { venue: 0 }).into()],
        }],
        ..Default::default()
    }
}
