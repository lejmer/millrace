#[path = "../examples/markets/scenario.rs"]
mod scenario;

use millrace::dynamics::{
    Account, CancellationRule, Claim, DynamicPlan, EffectIr, Fault, Kind, Posting, ReadIr, Run, ScenarioIr, Value,
    compile_scenario,
};
use millrace::market::{
    Decision, MarketOpIr as Op, Netting, Phase, Provider, Quote, Refusal, ResourceChange, Selection, Service, Status,
};
use scenario::{action, exchange, instruction, order, price, shares, system};

fn money(minor: i64) -> ReadIr {
    ReadIr::Literal(Value::Money { unit: 0, minor })
}

fn advance(s: &mut ScenarioIr, t: u64, from: u32, to: u32, n: i64) {
    let id = s.claims.len() as u32;

    s.claims.push(Claim {
        key: u64::from(id),
        from,
        to,
        amount: n,
        loan: true,
    });

    action(
        s,
        t,
        from,
        EffectIr::Transfer {
            from: ReadIr::Literal(Value::Account(from)),
            to: ReadIr::Literal(Value::Account(to)),
            amount: money(n),
            posting: Posting::Advance(id),
            priority: None,
            notice: None,
        }
        .into(),
    );
}

fn run(plan: &DynamicPlan, t: u64) -> Run<'_> {
    let mut r = Run::new(plan).unwrap();

    r.advance(t, &mut ()).unwrap();
    assert!(r.resources().valid(plan, r.balances(), r.posted()));
    assert!(r.market().valid(&plan.market, r.resources()));

    r
}

#[test]
fn reciprocal_debt_rolls_forward_and_survives_default() {
    let mut s = exchange();

    advance(&mut s, 1, 4, 0, 1000);

    for (tick, actor, operation, amount) in [
        (2, 4, Service::Interest { basis_points: 500 }, None),
        (3, 0, Service::Repay, Some(300)),
        (4, 4, Service::Default, None),
        (5, 0, Service::Recover, Some(500)),
        (6, 4, Service::WriteOff, None),
    ] {
        instruction(
            &mut s,
            tick,
            actor,
            Op::Service { claim: 0, operation, amount: amount.map(money) },
        )
    }

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();

    for (t, n, cash, phase) in [
        (1, 1000, 11000, Phase::Active),
        (2, 1050, 11000, Phase::Active),
        (3, 750, 10700, Phase::Active),
        (4, 750, 10700, Phase::Defaulted),
        (5, 250, 10200, Phase::Defaulted),
        (6, 0, 10200, Phase::WrittenOff),
    ] {
        r.advance(t, &mut ()).unwrap();
        assert_eq!(r.exposure(0), Some((0, 4, n)));
        assert_eq!(r.balances()[0], cash);
        assert_eq!(r.balances()[4], 20000 - cash);
        assert_eq!(r.resources().debts[0].phase, phase);
        r = Run::restore(&p, &r.checkpoint().unwrap()).unwrap();
    }
}

#[test]
fn grant_checks_cover_issuance_hidden_uses_and_expiry() {
    let mut s = exchange();
    let mut bad = s.clone();

    bad.market.provider.as_mut().unwrap().issues[2].scope = 8;
    assert_eq!(compile_scenario(bad).unwrap_err().fault, Fault::Provider);

    let mut bad = s.clone();

    bad.market.provider.as_mut().unwrap().issues[2].serial = 0;
    assert_eq!(compile_scenario(bad).unwrap_err().fault, Fault::Provider);

    let mut bad = s.clone();

    instruction(&mut bad, 3, 1, order(0, 0, 1, 10));
    bad.routes[1].actions[0].when = Some(ReadIr::Literal(Value::Bool(false)));
    assert_eq!(compile_scenario(bad).unwrap_err().fault, Fault::Access);
    s.market.provider.as_mut().unwrap().issues[1].until = 2;
    instruction(&mut s, 1, 1, order(1, 0, 1, 10));
    instruction(&mut s, 2, 0, order(0, 0, 1, 10));

    let p = compile_scenario(s).unwrap();
    let mut r = run(&p, 1);

    assert_eq!(r.advance(2, &mut ()).unwrap_err().fault, Fault::Provider);
    assert!(r.market().trades.is_empty());
    assert_eq!(r.resources().locked[0], 0);
    assert_eq!(r.resources().positions[1].offered, 1);
}

#[test]
fn custody_and_marks_reconcile_and_failed_postings_publish_nothing() {
    let mut s = exchange();

    s.market.instruments[0].multiplier = 5;

    instruction(
        &mut s,
        1,
        3,
        Op::Supply {
            position: 0,
            change: ResourceChange::Issue,
            quantity: shares(8),
        },
    );

    instruction(&mut s, 2, 0, Op::Move { from: 0, to: 2, quantity: shares(4) });

    instruction(
        &mut s,
        3,
        2,
        Op::Supply {
            position: 2,
            change: ResourceChange::Retire,
            quantity: shares(1),
        },
    );

    instruction(&mut s, 3, 3, Op::Mark { instrument: 0, price: price(120) });
    instruction(&mut s, 4, 3, Op::Mark { instrument: 0, price: price(90) });
    advance(&mut s, 4, 4, 0, 400);
    s.claims[0].amount = 401;

    let p = compile_scenario(s).unwrap();
    let mut r = run(&p, 3);

    assert_eq!(r.resources().supply, [27]);
    assert_eq!(r.resources().valuation(&p, 2), Some(7800));
    assert_eq!(r.advance(4, &mut ()).unwrap_err().fault, Fault::Invariant);
    assert_eq!(r.resources().marks, [120]);
    assert_eq!(r.exposure(0), Some((0, 4, 0)));
    assert_eq!(r.balances()[0], 10000);
}

#[test]
fn dated_quotes_require_direction_exactness_and_both_cash_legs() {
    let mut s = exchange();
    let account = |owner, unit, opening| Account { owner, unit, opening, delegates: vec![] };

    s.accounts.extend([account(0, 2, 0), account(4, 2, 250)]);
    s.market.provider = Some(Provider::issue(9, &s.accounts));

    s.market.quotes.push(Quote {
        dealer: 4,
        base_account: 4,
        terms_account: 6,
        base: 0,
        terms: 2,
        numerator: 3,
        denominator: 2,
        increment: 2,
        from: 1,
        until: 3,
    });

    let fx = |from, to, n| Op::Convert { quote: 0, from, to, amount: money(n) };
    let mut bad = s.clone();

    instruction(&mut bad, 1, 0, fx(5, 0, 100));
    assert_eq!(compile_scenario(bad).unwrap_err().fault, Fault::Quote);

    for t in 1..=3 {
        instruction(&mut s, t, 0, fx(0, 5, 100))
    }

    let p = compile_scenario(s).unwrap();
    let mut r = run(&p, 2);

    assert_eq!(r.balances(), [9900, 0, 0, 0, 10100, 150, 100]);

    assert!(matches!(
        r.market().events[1].decision,
        Decision::Conversion { received: None, .. }
    ));

    assert_eq!(r.advance(3, &mut ()).unwrap_err().fault, Fault::Quote);
}

#[test]
fn price_time_partial_fills_and_costs() {
    let mut s = exchange();

    s.market.instruments[0].multiplier = 2;
    instruction(&mut s, 1, 1, order(1, 0, 4, 99));
    instruction(&mut s, 2, 2, order(2, 0, 4, 99));

    instruction(
        &mut s,
        3,
        1,
        Op::Amend {
            ticket: 1,
            rank: 0,
            quantity: shares(6),
            limit: price(99),
        },
    );

    instruction(&mut s, 4, 0, order(0, 0, 5, 101));

    let p = compile_scenario(s).unwrap();
    let mut r = run(&p, 4);
    let trades = &r.market().trades;

    assert_eq!(
        trades
            .iter()
            .map(|t| (t.sell, t.price, t.quantity, t.amount))
            .collect::<Vec<_>>(),
        [(2, 99, 4, 792), (1, 99, 1, 198)]
    );

    assert_eq!(r.market().book.orders[1].remaining, 5);
    assert_eq!(r.available(0), Some(9950));
    assert_eq!(r.market().unsettled(0).count(), 2);
    r.advance(6, &mut ()).unwrap();
    assert_eq!(r.balances(), [9005, 198, 792, 5, 10000]);
    assert_eq!(r.resources().locked[0], 0);
    assert_eq!(r.market().unsettled(0).count(), 0);
}

#[test]
fn invalid_amendments_preserve_the_book_and_prices_have_a_single_producer() {
    let mut s = exchange();

    s.market.venues[0].tick = 5;
    s.market.venues[0].lot = 2;
    instruction(&mut s, 1, 1, order(1, 0, 4, 100));

    instruction(
        &mut s,
        2,
        1,
        Op::Amend {
            ticket: 1,
            rank: 0,
            quantity: shares(12),
            limit: price(95),
        },
    );

    instruction(&mut s, 3, 0, order(0, 0, 2, 103));
    instruction(&mut s, 4, 0, order(0, 0, 3, 105));
    instruction(&mut s, 100, 0, order(0, 0, 4, 105));

    let p = compile_scenario(s.clone()).unwrap();
    let r = run(&p, 100);

    assert_eq!(r.market().book.orders[1].remaining, 4);

    assert_eq!(
        r.market()
            .events
            .iter()
            .filter_map(|e| if let Decision::Order { refusal, .. } = e.decision {
                refusal
            } else {
                None
            })
            .collect::<Vec<_>>(),
        [
            Refusal::Inventory,
            Refusal::Tick,
            Refusal::Lot,
            Refusal::Session
        ]
    );

    s.routes[1].fields.push(Kind::Price { unit: 0, asset: 1 });
    s.market.instruments[0].price_feed = Some(1);
    assert_eq!(compile_scenario(s).unwrap_err().fault, Fault::PriceSource);
}

#[test]
fn venue_alone_resolves_simultaneous_withdrawal() {
    for rule in [
        CancellationRule::CancelFirst,
        CancellationRule::ExecuteFirst,
        CancellationRule::RejectTie,
    ] {
        for reverse in [false, true] {
            let mut s = exchange();

            s.market.venues[0].tie = rule;
            instruction(&mut s, 1, 1, order(1, 0, 3, 100));
            instruction(&mut s, 2, 1, Op::Withdraw { ticket: 1 });
            instruction(&mut s, 2, 0, order(0, 1, 2, 100));

            if reverse {
                s.events[1].id = 20;
                s.events.reverse();
            }

            let p = compile_scenario(s).unwrap();
            let mut r = run(&p, 1);
            let result = r.advance(2, &mut ());

            match rule {
                CancellationRule::RejectTie => {
                    assert_eq!(result.unwrap_err().fault, Fault::Conflict);

                    assert_eq!(r.market().book.orders[1].status, Status::Open)
                }
                _ => {
                    result.unwrap();

                    assert_eq!(
                        r.market().trades.len(),
                        usize::from(matches!(rule, CancellationRule::ExecuteFirst))
                    );

                    assert_eq!(r.resources().positions[1].offered, 0);
                }
            }
        }
    }
}

#[test]
fn exact_joint_price_and_competing_allocations() {
    let mut s = exchange();

    s.market.problems.push(system());
    s.market.venues[0].auction = Some(0);
    instruction(&mut s, 1, 1, order(1, 2, 5, 94));
    instruction(&mut s, 1, 2, order(2, 1, 4, 94));
    instruction(&mut s, 1, 0, order(0, 0, 8, 98));
    instruction(&mut s, 1, 3, Op::Solve { problem: 0 });

    let p = compile_scenario(s.clone()).unwrap();
    let r = run(&p, 3);

    assert_eq!(r.market().solution(0).unwrap(), [97, 6]);
    assert_eq!(r.balances(), [9412, 194, 388, 6, 10000]);
    s.routes[3].actions[0] = EffectIr::Market(order(0, 0, 5, 98)).into();

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();

    assert_eq!(r.advance(1, &mut ()).unwrap_err().fault, Fault::NoSolution);
    assert!(r.market().solution(0).is_none());
    assert!(r.market().trades.is_empty());
    assert_eq!(r.resources().positions[1].units, 10);
}

#[test]
fn joint_search_uses_the_assignment_as_its_stack() {
    let mut scenario = exchange();
    let mut problem = system();
    let mut fixed = problem.variables[1].clone();

    fixed.upper = fixed.lower;
    problem.budget = 100_000;

    for index in 2..10_000 {
        fixed.name = format!("fixed_{index}");
        problem.variables.push(fixed.clone());
    }

    scenario.market.problems.push(problem);
    instruction(&mut scenario, 1, 3, Op::Solve { problem: 0 });

    let plan = compile_scenario(scenario).unwrap();
    let result = run(&plan, 1);
    let solution = result.market().solution(0).unwrap();

    assert_eq!(solution.len(), 10_000);
    assert_eq!(&solution[..2], &[97, 6]);
    assert!(solution[2..].iter().all(|&x| x == 0));
}

#[test]
fn joint_selection_never_publishes_an_unverified_iterate() {
    let mut s = exchange();

    instruction(&mut s, 1, 3, Op::Solve { problem: 0 });

    let mut p = system();

    p.constraints.remove(1);

    for (selection, budget, result) in [
        (Selection::Unique, 1000, Err(Fault::MultipleSolutions)),
        (Selection::LexicographicMin, 1000, Ok([90, 20])),
        (Selection::LexicographicMax, 1000, Ok([100, 0])),
        (Selection::Unique, 2, Err(Fault::SolverBudget)),
        (Selection::Any, 2, Ok([97, 6])),
    ] {
        p.selection = selection;
        p.budget = budget;
        p.fallback = (selection == Selection::Any).then(|| vec![97, 6]);
        s.market.problems = vec![p.clone()];

        let plan = compile_scenario(s.clone()).unwrap();
        let mut r = Run::new(&plan).unwrap();

        assert_eq!(
            r.advance(1, &mut ())
                .map(|_| <[i64; 2]>::try_from(r.market().solution(0).unwrap()).unwrap())
                .map_err(|e| e.fault),
            result
        );

        if result.is_err() {
            assert!(r.market().events.is_empty())
        }
    }

    s.market.problems[0].fallback = Some(vec![97, 7]);
    assert_eq!(compile_scenario(s.clone()).unwrap_err().fault, Fault::NoSolution);
    s.market.problems[0] = system();
    s.market.problems[0].constraints[0].rhs = 201;

    let plan = compile_scenario(s).unwrap();

    assert_eq!(
        Run::new(&plan).unwrap().advance(1, &mut ()).unwrap_err().fault,
        Fault::NoSolution
    );
}

#[test]
fn gross_requires_funding_but_netting_offsets_the_same_trades() {
    let mut s = exchange();

    s.accounts[0].opening = 120;
    s.accounts[1].opening = 10;
    s.market.positions[0].opening = 1;

    for (actor, ticket, q) in [(1, 1, 2), (0, 0, 2), (0, 4, 1), (1, 3, 1)] {
        instruction(&mut s, 1, actor, order(ticket, ticket, q, 100))
    }

    advance(&mut s, 4, 4, 0, 200);
    advance(&mut s, 4, 4, 1, 200);

    for tick in [5, 6] {
        instruction(&mut s, tick, 3, Op::Clear { venue: 0 })
    }

    let p = compile_scenario(s.clone()).unwrap();
    let r = run(&p, 3);

    assert_eq!(r.market().unsettled(0).count(), 2);

    let mut gaps = r
        .market()
        .events
        .iter()
        .filter_map(|e| {
            if let Decision::Shortfall { account, missing, .. } = e.decision {
                Some((account, missing))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();

    gaps.sort_unstable();
    assert_eq!(gaps, [(0, 82), (1, 91)]);
    assert_eq!(r.resources().locked[0], 20);
    assert_eq!(r.balances()[0], 120);

    let mut resumed = Run::restore(&p, &r.checkpoint().unwrap()).unwrap();

    resumed.advance(6, &mut ()).unwrap();
    assert_eq!(resumed.balances(), [218, 309, 0, 3, 9600]);
    assert_eq!(resumed.market().unsettled(0).count(), 0);
    s.market.venues[0].netting = Netting::Multilateral;

    let p = compile_scenario(s).unwrap();
    let r = run(&p, 3);

    assert_eq!(r.balances(), [18, 109, 0, 3, 10000]);
    assert_eq!(r.market().unsettled(0).count(), 0);
}

#[test]
fn reduction_keeps_priority_and_duplicate_rank_is_a_conflict() {
    let mut s = exchange();

    instruction(&mut s, 1, 1, order(1, 1, 6, 99));
    instruction(&mut s, 1, 2, order(2, 2, 4, 99));

    instruction(
        &mut s,
        2,
        1,
        Op::Amend {
            ticket: 1,
            rank: 0,
            quantity: shares(3),
            limit: price(99),
        },
    );

    instruction(&mut s, 3, 0, order(0, 0, 4, 100));

    let p = compile_scenario(s.clone()).unwrap();
    let mut r = run(&p, 2);
    let bytes = r.checkpoint().unwrap();

    r.advance(5, &mut ()).unwrap();
    assert_eq!(r.balances(), [9600, 297, 99, 4, 10000]);

    let mut restored = Run::restore(&p, &bytes).unwrap();

    restored.advance(5, &mut ()).unwrap();
    assert_eq!(r.checkpoint().unwrap(), restored.checkpoint().unwrap());
    s.routes[2].actions[0] = EffectIr::Market(order(2, 1, 4, 99)).into();

    let other = compile_scenario(s).unwrap();

    assert_eq!(Run::restore(&other, &bytes).err().unwrap().fault, Fault::Revision);

    assert_eq!(
        Run::new(&other).unwrap().advance(1, &mut ()).unwrap_err().fault,
        Fault::Conflict
    );
}

#[test]
fn collateral_cannot_be_spent_and_same_batch_receipts_cannot_be_resold() {
    let mut s = exchange();

    s.accounts[0].opening = 40;
    instruction(&mut s, 1, 1, order(1, 0, 4, 100));
    instruction(&mut s, 1, 0, order(0, 1, 4, 100));
    instruction(&mut s, 1, 0, order(4, 2, 4, 101));
    advance(&mut s, 1, 0, 2, 1);

    let p = compile_scenario(s).unwrap();
    let r = run(&p, 1);

    assert_eq!(r.available(0), Some(0));
    assert_eq!(r.posted(), [false]);

    assert!(matches!(
        r.market().events.last().unwrap().decision,
        Decision::Order { refusal: Some(Refusal::Inventory), .. }
    ));
}

#[test]
fn a_forged_fill_cannot_enter_the_authenticated_inbox() {
    let mut s = exchange();
    let mut fill = s.routes[0].clone();

    fill.name = "Fill".into();
    fill.event = "Fill".into();
    fill.fields = vec![Kind::Int, Kind::Bool, Kind::Money(0)];
    fill.actions.clear();
    fill.recipient = 0;
    s.routes.push(fill);
    s.market.positions[0].fill = Some(1);

    action(
        &mut s,
        1,
        3,
        EffectIr::Send {
            route: 1,
            delay: 0,
            fields: vec![
                ReadIr::Literal(Value::Int(0)),
                ReadIr::Literal(Value::Bool(true)),
                money(100),
            ],
        }
        .into(),
    );

    assert_eq!(compile_scenario(s).unwrap_err().fault, Fault::Access);
}

#[test]
fn protected_reads_recheck_expiry_even_on_historical_messages() {
    let mut s = exchange();

    s.market.provider.as_mut().unwrap().issues[0].until = 2;
    action(&mut s, 1, 0, EffectIr::Record(ReadIr::Field(0)).into());
    s.routes[1].fields.push(Kind::Account(0));
    s.events[0].fields.push(Value::Account(0));
    action(&mut s, 2, 0, EffectIr::Record(ReadIr::Visible { route: 1, field: 0 }).into());

    let p = compile_scenario(s).unwrap();
    let mut r = run(&p, 1);

    assert_eq!(r.advance(2, &mut ()).unwrap_err().fault, Fault::Provider);
}

#[test]
fn separate_venues_cannot_use_identity_as_a_liquidity_priority() {
    let mut s = exchange();

    s.accounts[0].opening = 10;

    let mut venue = s.market.venues[0].clone();

    venue.clearing_route = 1;
    s.market.venues.push(venue);

    let mut route = s.routes[0].clone();

    route.name = "SecondClear".into();
    route.actions[0] = EffectIr::Market(Op::Clear { venue: 1 }).into();
    s.routes.push(route);

    let mut ticket = s.market.tickets[0];

    ticket.venue = 1;
    ticket.key = 15;
    s.market.tickets.push(ticket);
    instruction(&mut s, 1, 0, order(0, 0, 1, 100));
    instruction(&mut s, 1, 0, order(5, 0, 1, 100));

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();

    assert_eq!(r.advance(1, &mut ()).unwrap_err().fault, Fault::Conflict);
    assert_eq!(r.available(0), Some(10));
    assert!(r.market().events.is_empty());
}

#[test]
fn settlement_survives_expiry_without_authorizing_new_orders() {
    let mut s = exchange();

    instruction(&mut s, 1, 1, order(1, 0, 1, 100));
    instruction(&mut s, 1, 0, order(0, 1, 1, 100));
    instruction(&mut s, 4, 3, Op::Clear { venue: 0 });
    instruction(&mut s, 5, 0, order(0, 0, 1, 100));

    for g in &mut s.market.provider.as_mut().unwrap().issues {
        g.until = 2
    }

    let p = compile_scenario(s).unwrap();
    let r = run(&p, 2);
    let mut restored = Run::restore(&p, &r.checkpoint().unwrap()).unwrap();

    restored.advance(4, &mut ()).unwrap();
    assert_eq!(restored.balances(), [9899, 100, 0, 1, 10000]);
    assert_eq!(restored.available(0), Some(9899));
    assert_eq!(restored.market().unsettled(0).count(), 0);
    assert_eq!(restored.advance(5, &mut ()).unwrap_err().fault, Fault::Provider);
}

#[test]
fn loan_discharge_survives_expiry_but_increasing_exposure_does_not() {
    let mut s = exchange();

    advance(&mut s, 1, 4, 0, 200);
    s.market.provider.as_mut().unwrap().issues[0].until = 2;

    instruction(
        &mut s,
        2,
        0,
        Op::Service {
            claim: 0,
            operation: Service::Repay,
            amount: Some(money(100)),
        },
    );

    instruction(
        &mut s,
        3,
        4,
        Op::Service {
            claim: 0,
            operation: Service::Interest { basis_points: 100 },
            amount: None,
        },
    );

    let p = compile_scenario(s).unwrap();
    let mut r = run(&p, 2);

    assert_eq!(r.exposure(0), Some((0, 4, 100)));
    assert_eq!(r.advance(3, &mut ()).unwrap_err().fault, Fault::Provider);
    assert_eq!(r.exposure(0), Some((0, 4, 100)));
}

#[test]
fn untraced_solutions_retain_only_the_current_vector() {
    let mut s = exchange();

    s.retention = millrace::dynamics::Retention::Required { archive: vec![], trace: false };
    s.market.problems.push(system());

    for tick in 1..=12 {
        instruction(&mut s, tick, 3, Op::Solve { problem: 0 })
    }

    let p = compile_scenario(s).unwrap();
    let r = run(&p, 12);

    assert_eq!(r.market().solution(0).unwrap(), [97, 6]);
    assert_eq!(r.market().solutions.len(), 2);
    assert_eq!(r.market().events.len(), 1);
    assert!(r.trace().is_empty());
}

#[test]
fn dimensions_are_checked_even_for_unused_joint_problems() {
    let mut s = exchange();

    s.market.problems.push(system());

    for wrong in [
        Kind::Money(0),
        Kind::Price { unit: 2, asset: 1 },
        Kind::Price { unit: 0, asset: 2 },
        Kind::Int,
    ] {
        let mut candidate = s.clone();

        candidate.market.problems[0].constraints[0].coefficient_units[0].denominator = wrong;
        assert_eq!(compile_scenario(candidate).unwrap_err().fault, Fault::RowDimension);
    }

    let mut missing = s.clone();

    missing.market.problems[0].constraints[0].coefficient_units.clear();
    assert_eq!(compile_scenario(missing).unwrap_err().fault, Fault::RowDimension);
    s.market.problems[0].constraints[2].unit = Kind::Money(1);
    assert_eq!(compile_scenario(s).unwrap_err().fault, Fault::RowDimension);
}
