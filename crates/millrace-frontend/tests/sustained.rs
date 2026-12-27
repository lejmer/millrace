use millrace::dynamics::{Commit, Progress, Run};
use millrace_diagnostics::IssueKind;
use millrace_frontend::{Workspace, dynamics::Simulation};
use millrace_source::{SourceRevision, SourceSnapshot};
use serde_json::{Value as Json, json};

const SECTORS: &str = include_str!("../../../examples/dynamics/sectors.mr");
const SESSION: &str = include_str!("../../../examples/markets/session.mr");

fn sectors() -> Json {
    serde_json::from_str(include_str!("../../../examples/dynamics/sectors.json")).unwrap()
}

fn market() -> Json {
    serde_json::from_str(include_str!("../../../examples/markets/session.json")).unwrap()
}

fn compile(module: &str, text: &str, job: Json) -> Result<Simulation, IssueKind> {
    let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, format!("{module}.mr"), text).unwrap();
    let site = doc.span(0..6).unwrap();

    Workspace::standard()
        .update(doc)
        .unwrap()
        .simulation(module, serde_json::from_value(job).unwrap(), site)
        .map_err(|issue| issue.kind)
}

fn control(ceiling: i64, delay: u64) -> Simulation {
    let mut job = sectors();
    let e = &mut job["economy"];

    e["parameters"] = json!({"outside.weather.intensity":{"Real":0.0}});
    e["services"]["desks"]["line"]["ceiling"] = json!(ceiling);
    e["services"]["books"]["equities"]["settlement_delay"] = json!(delay);

    compile("sectors", SECTORS, job).unwrap()
}

#[test]
fn working_capital_and_the_first_changed_decision() {
    for (limit, delay, issued, hired, sold, debt) in [
        (200, 30, 1, 1, 4, 0),
        (100, 30, 0, 0, 0, 0),
        (200, 10800, 1, 0, 0, 100),
        (100, 10800, 0, 0, 0, 0),
    ] {
        let sim = control(limit, delay);
        let mut vm = sim.prepare().unwrap();
        let mut run = Run::new(&sim.plan).unwrap();
        let cash = |r: &Run<'_>, name: &str| r.balances()[sim.account_paths.iter().position(|n| n == name).unwrap()];

        run.advance(22230, &mut vm).unwrap();
        assert_eq!(cash(&run, "firm.cash"), 0);
        assert_eq!(run.market().unsettled(0).count(), 1);
        run.advance(22231, &mut vm).unwrap();

        let proceeds = if delay == 30 {
            100
        } else {
            0
        };

        assert_eq!(cash(&run, "firm.cash"), proceeds);
        run.advance(25499, &mut vm).unwrap();
        assert_eq!(cash(&run, "firm.cash"), proceeds);
        run.advance(25500, &mut vm).unwrap();
        assert_eq!(cash(&run, "firm.cash"), proceeds + issued * 200);
        run.advance(28800, &mut vm).unwrap();
        assert_eq!(cash(&run, "family.cash"), 300 * hired);
        run.advance(86399, &mut vm).unwrap();

        let registers = run.market().registers.as_ref().unwrap();

        assert_eq!(registers.production[0].shifts, hired as u64);
        assert_eq!(registers.production[0].sold, sold);
        assert_eq!(registers.lines[0].outstanding, debt);
        assert_eq!(registers.lines[0].loans.front().is_some_and(|l| l.defaulted), debt != 0);

        run.advance(90000, &mut vm).unwrap();
        assert_eq!(run.market().registers.as_ref().unwrap().lines[0].outstanding, 0);
    }
}

fn replay(sim: &Simulation, cut: u64, end: u64) {
    let grid = sim.series.as_ref().unwrap();
    let mut vm = sim.prepare().unwrap();
    let mut run = Run::new(&sim.plan).unwrap();
    let mut stream = grid.stream(&run, false).unwrap();
    let mut batch = Commit::new(true);
    let cash = run.balances().iter().sum::<i64>();
    let mut saved = None;
    let mut expected = None;

    for horizon in [cut, end, end] {
        let mut rows = vec![];

        loop {
            let step = run.step_into(horizon, &mut vm, &mut batch).unwrap();

            assert_eq!(cash, run.balances().iter().sum::<i64>());

            for (i, &supply) in run.resources().supply.iter().enumerate() {
                let total: i64 = run
                    .resources()
                    .positions
                    .iter()
                    .zip(&sim.plan.market.positions)
                    .filter(|(_, p)| p.instrument as usize == i)
                    .map(|(p, _)| p.units)
                    .sum();

                assert_eq!(total, supply);
            }

            stream
                .observe(&run, step, &batch, &mut |s| {
                    rows.push(s);

                    Ok::<_, ()>(())
                })
                .unwrap();

            if step == Progress::Complete {
                break;
            }
        }

        let image = stream.checkpoint(&run).unwrap();

        if horizon == cut {
            saved = Some(image);
        } else if let Some(result) = expected {
            assert_eq!(result, (rows, image));
            break;
        } else {
            assert!(!rows.is_empty());
            expected = Some((rows, image));
            (run, stream) = grid.restore(saved.as_ref().unwrap(), |b| Run::restore(&sim.plan, b)).unwrap();
            vm = sim.prepare().unwrap();
        }
    }
}

#[test]
fn restore_open_period_with_a_loan_and_unsettled_sale() {
    replay(&control(200, 10800), 26000, 172799);
}

#[test]
fn restore_family_orders_and_the_open_tape() {
    let source = SESSION.replace("count 100000", "count 48").replace("0.000005", "0.001");
    let sim = compile("session", &source, market()).unwrap();

    replay(&sim, 35000000000, 57601000000);
}

#[test]
fn substitution_preserves_exogenous_times_and_marks() {
    let mut history = None;

    for (fixed, ceiling, delay) in [false, true]
        .into_iter()
        .flat_map(|fixed| [(fixed, 200, 30), (fixed, 100, 30), (fixed, 200, 10800)])
    {
        let mut job = sectors();

        job["economy"]["services"]["desks"]["line"]["ceiling"] = json!(ceiling);
        job["economy"]["services"]["books"]["equities"]["settlement_delay"] = json!(delay);

        if fixed {
            job["economy"]["substitutions"] = json!({"family.consumer":"FixedBasket"});
        }

        let sim = compile("sectors", SECTORS, job).unwrap();
        let mut vm = sim.prepare().unwrap();
        let mut run = Run::new(&sim.plan).unwrap();
        let mut batch = Commit::new(true);
        let mut shocks = vec![];

        loop {
            let progress = run.step_into(86400 * 30 - 1, &mut vm, &mut batch).unwrap();

            for delivery in batch.deliveries() {
                if sim.plan.route_name(delivery.route) == "firmNews" {
                    let stress = delivery.fields.clone();

                    shocks.push((delivery.at, stress));
                }
            }

            if progress == Progress::Complete {
                break;
            }
        }

        assert!(!shocks.is_empty());
        assert_eq!(*history.get_or_insert_with(|| shocks.clone()), shocks);
    }
}

#[test]
fn selection_rejects_incompatible_providers_and_interventions() {
    for (path, value) in [
        ("/services/custody/pantry/asset", json!("sectors.ABC")),
        ("/services/commands/sale/operation", json!({"Ioc":"dealer.cash"})),
        ("/services/commands/loans/operation", json!({"Borrow":"absent"})),
        ("/metrics/requests/price", json!({"LastPrice":"firmNews"})),
    ] {
        let mut job = sectors();

        *job["economy"].pointer_mut(path).unwrap() = value;
        assert!(compile("sectors", SECTORS, job).is_err(), "{path}");
    }

    for (key, value) in [
        ("parameters", json!({"outside.weather.unknown":{"Real":0.1}})),
        ("parameters", json!({"outside.weather.intensity":{"Int":1}})),
        ("substitutions", json!({"family.consumer":"Bank"})),
    ] {
        let mut job = sectors();

        job["economy"][key] = value;
        assert!(compile("sectors", SECTORS, job).is_err());
    }
}

#[test]
fn managed_links_require_an_explicit_consumer_with_or_without_metrics() {
    let mut job = sectors();

    job["economy"]["services"]["commands"].as_object_mut().unwrap().remove("hiring");
    assert_eq!(compile("sectors", SECTORS, job.clone()).err(), Some(IssueKind::MissingConsumer));
    job["economy"].as_object_mut().unwrap().remove("metrics");
    assert_eq!(compile("sectors", SECTORS, job.clone()).err(), Some(IssueKind::MissingConsumer));
    job["economy"]["services"]["commands"]["hiring"] = json!({"operation":"Handler"});
    assert!(compile("sectors", SECTORS, job).is_ok());
}

#[test]
fn parameters_follow_dependencies_even_when_a_draw_is_uniform() {
    let mut job = market();
    let source = SESSION.replace("count 100000", "count 1");
    let constant = source.replace("risk = risk,", "risk = 1.0,");

    job["economy"]["parameters"] = json!({"clients.trade.risk":{"Real":1.25}});
    assert!(compile("session", &constant, job.clone()).is_ok());

    for text in [
        source.clone(),
        source.replace("risk = risk,", "risk = risk * 2.0,"),
        source
            .replace("count 1;", "count 20;")
            .replace("probability = 0.4", "probability = 0.0"),
    ] {
        let mut baseline = job.clone();

        baseline["economy"]["parameters"] = json!({});
        assert!(compile("session", &text, baseline).is_ok());
        assert_eq!(compile("session", &text, job.clone()).err(), Some(IssueKind::SampledParameter));
    }
}

#[test]
fn substitution_checks_published_result_types() {
    let mut job = sectors();

    job["economy"]["substitutions"] = json!({"family.consumer":"FixedBasket"});

    let source = SECTORS.replace(
        "out command orders: Purchase;",
        "out command orders: Purchase;\n    out funds: Money<SEK> = cash;",
    );

    assert!(compile("sectors", &source, job.clone()).is_ok());

    let mismatch = source.replacen("out funds: Money<SEK> = cash;", "out funds: bool = cash > 0;", 1);

    assert!(compile("sectors", &mismatch, sectors()).is_ok());
    assert!(compile("sectors", &mismatch, job).is_err());
}

#[test]
fn private_metrics_and_independent_daily_accounts() {
    use millrace::{dynamics::Value, series::Audience};
    use std::collections::BTreeMap;

    let sim = compile("sectors", SECTORS, sectors()).unwrap();
    let grid = sim.series.as_ref().unwrap();
    let account = |name: &str| sim.account_paths.iter().position(|p| p == name).unwrap();
    let family = account("family.cash");
    let bank = account("bank.cash");
    let treasury = account("treasury.cash");

    let pantry = sim
        .plan
        .market
        .positions
        .iter()
        .position(|pos| {
            let instrument = &sim.plan.market.instruments[pos.instrument as usize];

            pos.account as usize == account("firm.cash") && sim.units[instrument.asset as usize] == "sectors.Bread"
        })
        .unwrap();

    for request in &grid.specification().requests {
        assert!(grid.select(&request.name, Audience::Owner).is_ok());
        assert!(grid.select(&request.name, Audience::Research).is_err());

        assert!(
            grid.select(&request.name, Audience::Actor(sim.plan.accounts[family].owner))
                .is_err()
        );
    }

    let mut vm = sim.prepare().unwrap();
    let mut r = Run::new(&sim.plan).unwrap();
    let mut stream = grid.stream(&r, false).unwrap();
    let mut batch = Commit::new(true);
    let mut prior_debt = 0;
    let mut prior_inventory = 0;
    let mut flows = BTreeMap::new();

    for day in 1..=3650 {
        let cash = r.balances().to_vec();
        let prior_sold = r.market().registers.as_ref().unwrap().production[0].sold;

        flows.clear();

        loop {
            let progress = r.step_into(day * 86400 - 1, &mut vm, &mut batch).unwrap();

            assert_eq!(r.balances().iter().sum::<i64>(), 10_000_100);

            stream
                .observe(&r, progress, &batch, &mut |s| {
                    let name = grid.specification().requests[s.request].name.as_str();

                    let n = match s.value {
                        Some(Value::Shares { units: n, .. } | Value::Money { minor: n, .. } | Value::Int(n)) => n,
                        _ => return Ok::<_, ()>(()),
                    };

                    assert!(flows.insert(name, n).is_none());

                    Ok(())
                })
                .unwrap();

            if progress == Progress::Complete {
                break;
            }
        }

        let delta = |i: usize| r.balances()[i] - cash[i];
        let registers = r.market().registers.as_ref().unwrap();
        let sold = registers.production[0].sold - prior_sold;
        let inventory = r.resources().positions[pantry].units;
        let debt = registers.lines[0].outstanding;

        assert_eq!(flows["wages"], 300 * flows["employment"]);
        assert_eq!(flows["spending"], 100 * sold);
        assert_eq!(flows["inventory"], inventory);
        assert_eq!(flows["arrears"], debt);
        assert_eq!(flows["savings"], r.balances()[family]);
        assert_eq!(inventory - prior_inventory, flows["output"] - sold);
        assert_eq!(delta(family), flows["wages"] + flows["benefits"] - flows["spending"]);
        assert_eq!(delta(treasury), flows["tax"] - flows["benefits"]);
        assert_eq!(delta(bank), flows["repayment"] - flows["borrowing"]);
        assert_eq!(debt - prior_debt, -delta(bank) - flows["loss"]);
        prior_debt = debt;
        prior_inventory = inventory;
    }
}

#[test]
fn rust_service_reads_keep_the_requested_operation() {
    use millrace::dynamics::Fault;
    use millrace_model_ir::{dynamics::ScenarioIr, economy::Argument};
    use millrace_symbols::dynamics::{Account, Kind};
    use millrace_type_checker::economy::service_read;

    let s = ScenarioIr {
        accounts: vec![Account { owner: 0, unit: 0, opening: 0, delegates: vec![] }],
        ..ScenarioIr::default()
    };

    for (arg, kind) in [
        (Argument::Principal("cash".into()), Kind::Shares(1)),
        (Argument::Inventory("cash".into()), Kind::Money(0)),
    ] {
        assert!(matches!(service_read(&s, 0, &arg, kind, 0), Err(Fault::Type)));
        assert!(matches!(service_read(&s, 0, &arg, kind, 1), Err(Fault::Access)));
    }
}

#[test]
fn population_slots_do_not_redirect_singleton_loans_or_stock() {
    // Dealers sort before the firm and worker, moving their physical slots.
    let text = SECTORS.replace("actor dealer: Dealer;", "pop dealer: Dealer count 3;");
    let mut job = sectors();

    job["economy"]["parameters"] = json!({"outside.weather.intensity":{"Real":0.0}});

    let sim = compile("sectors", &text, job).unwrap();
    let mut vm = sim.prepare().unwrap();
    let mut run = Run::new(&sim.plan).unwrap();

    run.advance(25500, &mut vm).unwrap();
    assert_eq!(run.market().registers.as_ref().unwrap().lines[0].outstanding, 200);
    run.advance(86399, &mut vm).unwrap();

    let registers = run.market().registers.as_ref().unwrap();

    assert_eq!(registers.production[0].shifts, 1);
    assert_eq!(registers.production[0].sold, 4);
    assert_eq!(registers.lines[0].outstanding, 0);
    replay(&sim, 25500, 86399);
}

#[test]
fn singleton_service_never_silently_selects_the_first_member() {
    let text = SECTORS.replace("actor dealer: Dealer;", "pop dealer: Dealer count 1;");

    for (table, field) in [
        ("desks", "lender"),
        ("desks", "borrower"),
        ("shops", "worker"),
    ] {
        let mut job = sectors();
        let services = &mut job["economy"]["services"];

        let template = if table == "shops" {
            "bakery"
        } else {
            "line"
        };

        let mut spare = services[table][template].clone();

        if field == "borrower" {
            // Keep the original lender's principal read unambiguous.
            spare["lender"] = json!("treasury.cash");
        }

        spare[field] = json!("dealer.cash");
        services[table]["unused"] = spare;

        // Even a dormant contract must be checked before lowering.
        let error = compile("sectors", &text, job).err().expect("population service party accepted");

        assert!(
            matches!(error, IssueKind::Dynamics(millrace::dynamics::Fault::Incompatible, false)),
            "{field}: {error:?}"
        );
    }
}
