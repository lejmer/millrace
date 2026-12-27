use millrace::dynamics::{Commit, Progress, Run};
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

fn compile(module: &str, text: &str, job: Json) -> Option<Simulation> {
    let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, format!("{module}.mr"), text).unwrap();
    let site = doc.span(0..6).unwrap();

    Workspace::standard()
        .update(doc)
        .unwrap()
        .simulation(module, serde_json::from_value(job).unwrap(), site)
        .ok()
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

    for fixed in [false, true] {
        let mut job = sectors();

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
        assert!(compile("sectors", SECTORS, job).is_none(), "{path}");
    }

    for (key, value) in [
        ("parameters", json!({"outside.weather.unknown":{"Real":0.1}})),
        ("parameters", json!({"outside.weather.intensity":{"Int":1}})),
        ("substitutions", json!({"family.consumer":"Bank"})),
    ] {
        let mut job = sectors();

        job["economy"][key] = value;
        assert!(compile("sectors", SECTORS, job).is_none());
    }
}
