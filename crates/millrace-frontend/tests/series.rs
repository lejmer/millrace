use millrace::dynamics::{Commit, Outcome, Progress, Run, Value};
use millrace::series::{Plan, Sample};
use millrace_frontend::{
    Workspace,
    dynamics::{Job, Simulation},
};
use millrace_source::{SourceRevision, SourceSnapshot};

fn build(text: &str, name: &str, job: Job) -> Simulation {
    let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 7 }, "test.mr", text).unwrap();
    let site = doc.span(0..6).unwrap();

    Workspace::standard().update(doc).unwrap().simulation(name, job, site).unwrap()
}

fn sample(sim: &Simulation, grid: &Plan, through: u64) -> (Vec<u8>, Vec<Sample>) {
    let mut r = Run::new(&sim.plan).unwrap();
    let mut vm = sim.prepare().unwrap();
    let mut commit = Commit::new(grid.envelopes());
    let mut reader = grid.stream(&r, false).unwrap();
    let mut rows = vec![];

    loop {
        let progress = r.step_into(through, &mut vm, &mut commit).unwrap();

        reader
            .observe(&r, progress, &commit, &mut |s| {
                rows.push(s);

                Ok::<_, ()>(())
            })
            .unwrap();

        if progress == Progress::Complete {
            break;
        }
    }

    reader
        .finish(&mut r, &mut |_| panic!("duplicate close"))
        .unwrap_or_else(|_: millrace::series::Error<()>| panic!());

    (r.checkpoint().unwrap(), rows)
}

#[test]
fn ten_year_days_match_an_independent_ledger_in_both_arms_and_the_refusal_case() {
    let source = include_str!("../../../docs/language/examples/turns.mr");

    for (args, days) in [
        ("regular = 4", 3650),
        ("regular = 10", 3650),
        ("regular = 4, reduced = 4", 1),
    ] {
        let text = source.replace("regular = 4", args);
        let mut job: Job = serde_json::from_str(include_str!("../../../examples/dynamics/turns-series.json")).unwrap();

        job.series.as_mut().unwrap().arm = args.into();

        let sim = build(&text, "circulation", job);

        assert_eq!(sim.account_paths, ["family.cash", "firm.cash"]);
        assert!(!sim.plan.trace);
        assert!(!sim.contracts.is_empty());

        let end = days * 86400 - 1;

        let (image, rows) = sample(&sim, sim.series.as_ref().unwrap(), end);

        let mut same = Run::new(&sim.plan).unwrap();

        same.advance(end, &mut sim.prepare().unwrap()).unwrap();
        assert_eq!(image, same.checkpoint().unwrap());

        let control = build(
            &text,
            "circulation",
            serde_json::from_str(include_str!("../../../examples/dynamics/turns.json")).unwrap(),
        );

        let mut full = Run::new(&control.plan).unwrap();

        full.advance(end, &mut control.prepare().unwrap()).unwrap();

        let mut payments = full.trace().iter().filter_map(|r| match r.outcome {
            Outcome::Payment { from, to, amount, accepted } => Some((r.at.tick, from, to, amount, accepted)),
            _ => None,
        });

        let mut balances = [0, 1000];
        let mut samples = rows.iter().peekable();

        for day in 0..days {
            let mut spent = 0;
            let mut refused = 0;

            for _ in 0..2 {
                let (t, from, to, amount, accepted) = payments.next().unwrap();

                assert_eq!(t / 86400, day);

                if accepted {
                    balances[from as usize] -= amount;
                    balances[to as usize] += amount;

                    if from == 0 {
                        spent += amount;
                    }
                } else if from == 0 {
                    refused += 1;
                }
            }

            let cash = |minor| Some(Value::Money { unit: 0, minor });

            for (id, value) in [
                cash(balances[1]),
                cash(balances[0]),
                cash(spent),
                Some(Value::Int(refused)),
            ]
            .into_iter()
            .enumerate()
            {
                let row = samples.next().unwrap();

                assert_eq!(
                    (row.request, row.period, row.close, row.value),
                    (id, day, (day + 1) * 86400 - 1, value)
                );
            }

            let mut distribution = balances;

            distribution.sort();

            let mut actual = vec![];

            while samples.peek().is_some_and(|s| s.period == day) {
                let row = samples.next().unwrap();

                actual.extend(std::iter::repeat_n(row.value, row.frequency.unwrap() as usize));
            }

            assert_eq!(actual, distribution.map(cash));

            if days == 1 {
                assert_eq!(refused, 1);
            }
        }

        assert!(samples.next().is_none() && payments.next().is_none());
    }
}

#[test]
fn passive_stock_observation_preserves_numerical_path() {
    let source = include_str!("../../../examples/dynamics/funding.mr");
    let job = serde_json::from_str(include_str!("../../../examples/dynamics/funding.json")).unwrap();
    let sim = build(source, "funding", job);
    let mut control = Run::new(&sim.plan).unwrap();

    control.advance(57720, &mut sim.prepare().unwrap()).unwrap();
    assert!(control.evidence().coordinate_trials > 0);

    let grid = Plan::bind(
        &sim.plan,
        serde_json::from_str(r#"{"arm":"run","period":37,"requests":[{"name":"cash","source":{"Balance":1}}]}"#)
            .unwrap(),
    )
    .unwrap();

    let (observed, rows) = sample(&sim, &grid, 57720);

    assert_eq!(observed, control.checkpoint().unwrap());
    assert_eq!(rows.len() as u64, (57721 - sim.plan.start) / 37);
    assert_eq!(rows.last().unwrap().close, sim.plan.start + rows.len() as u64 * 37 - 1);
}

#[test]
fn written_series_preserve_member_identity_and_derive_their_grid() {
    let text = include_str!("../../../docs/language/examples/population.mr");
    let job = serde_json::from_str(include_str!("../../../examples/dynamics/workday.json")).unwrap();
    let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 7 }, "test.mr", text).unwrap();
    let w = Workspace::standard().update(doc).unwrap();
    let generated = w.emit_study("workforce", "Workday").unwrap();

    let sim = build(&generated.text, "workforce", job);
    let grid = sim.series.as_ref().unwrap();

    let (_, rows) = sample(&sim, grid, 86399);

    assert_eq!(sim.request_sites.len(), 2);
    assert_eq!(rows.len(), 24);

    for i in 0..12 {
        assert_eq!(rows[i].member, rows[i + 12].member);
        assert!(rows[i].member.is_some());
        assert_eq!(rows[i].value, rows[i + 12].value);
    }

    let source = include_str!("../../../docs/language/examples/turns.mr").to_owned()
        + "
    expt Daily {using Circulation; record family.cash every 24 hours; record firm.pay.balance every 1440 minutes;}";

    let mut job: Job = serde_json::from_str(include_str!("../../../examples/dynamics/turns.json")).unwrap();

    job.experiment = Some("Daily".into());

    let sim = build(&source, "circulation", job);

    let (_, rows) = sample(&sim, sim.series.as_ref().unwrap(), 86399);

    assert_eq!(rows[0].value, Some(Value::Money { unit: 0, minor: 200 }));
    assert_eq!(rows[1].value, Some(Value::Money { unit: 0, minor: 800 }));
}

#[test]
fn source_checks_reject_misspellings_invalid_grids_and_ignored_clauses() {
    let text = include_str!("../../../docs/language/examples/population.mr");

    for (from, to) in [
        ("workers.clock.worked", "workers.clock.unknown"),
        ("24 hours", "0 seconds"),
        ("24 hours", "2 seconds"),
        ("record workers.clock.worked", "given true; record workers.clock.worked"),
        ("workers.clock.worked every 24 hours", "workers.clock.worked"),
    ] {
        let source = text.replacen(from, to, 1);
        let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "test.mr", source).unwrap();
        let w = Workspace::standard().update(doc).unwrap();

        assert!(w.diagnostics(1, &|| false).unwrap().has_errors(), "accepted {to}");
    }
}
