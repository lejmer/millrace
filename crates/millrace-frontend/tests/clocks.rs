use millrace::dynamics::{Run, Value};
use millrace_frontend::{
    Workspace,
    dynamics::{Job, Simulation},
};
use millrace_source::{SourceRevision, SourceSnapshot};

const SOURCE: &str = include_str!("../../../docs/language/examples/arrivals.mr");
const JOB: &str = include_str!("../../../examples/dynamics/arrivals.json");

fn compile(source: &str, job: Job) -> Result<Simulation, millrace_diagnostics::Issue> {
    let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "arrivals.mr", source).unwrap();
    let site = doc.span(0..6).unwrap();
    let w = Workspace::standard().update(doc).unwrap();

    w.simulation("arrivals", job, site)
}

fn job() -> Job {
    serde_json::from_str(JOB).unwrap()
}

#[test]
fn conditional() {
    let sim = compile(SOURCE, job()).unwrap();
    let mut vm = sim.prepare().unwrap();
    let mut run = Run::new(&sim.plan).unwrap();

    run.advance(5000, &mut vm).unwrap();
    assert_eq!(run.state(), &[Value::Real(2.); 4]);
    assert!(run.trace().len() > 40);
}

use millrace::dynamics::{Adapter, Commit, Delivery, Fault, Progress, RenewalLaw};

const PROCESS: &str = "traders.trading.orders";
const LAW: &str = "Intensity(rate = per_second(pace)) independent";
const TIMER: &str = "every 2 seconds after 0 seconds";

fn selected(clocks: serde_json::Value) -> Job {
    let mut json: serde_json::Value = serde_json::from_str(JOB).unwrap();

    json["economy"]["clocks"] = clocks;

    serde_json::from_value(json).unwrap()
}

fn collect(run: &mut Run<'_>, vm: &mut impl millrace::dynamics::Kernels, end: u64) -> Vec<Delivery> {
    let mut out = Commit::new(true);
    let mut events = vec![];

    while run.step_into(end, vm, &mut out).unwrap() != Progress::Complete {
        events.extend_from_slice(out.deliveries());
    }

    events
}

fn replay(times: &[u64]) -> Job {
    selected(serde_json::json!({"replay":{(PROCESS):times}}))
}

fn listed() -> String {
    SOURCE.replace(LAW, "Replay() independent")
}

#[test]
fn listed_bursts_match_scalar_and_survive_pending_report() {
    let src = listed();
    let mut job = replay(&[0, 10, 10, 2000]);
    let sim = compile(&src, job).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();
    let mut vm = sim.prepare().unwrap();
    let mut events = collect(&mut run, &mut vm, 10);

    assert_eq!(run.pending(), 12);

    let image = run.checkpoint().unwrap();
    let mut restored = Run::restore(&sim.plan, &image).unwrap();
    let tail = collect(&mut restored, &mut vm, 2025);

    assert_eq!(tail, collect(&mut run, &mut vm, 2025));
    assert_eq!(restored.checkpoint().unwrap(), run.checkpoint().unwrap());
    events.extend(tail);

    let reports = events
        .iter()
        .filter(|e| !e.fields.is_empty())
        .map(|e| e.at.tick)
        .collect::<Vec<_>>();

    assert_eq!(reports, [vec![25; 4], vec![35; 8], vec![2025; 4]].concat());
    assert_ne!(events[8].occurrence, events[9].occurrence);
    job = replay(&[0, 10, 10, 2000]);
    job.economy.as_mut().unwrap().clocks.scalar = true;

    let scalar = compile(&src, job).unwrap();

    assert_eq!(sim.plan.clocks.as_ref().unwrap().count, 2);
    assert_eq!(scalar.plan.clocks.as_ref().unwrap().count, 8);

    assert_eq!(
        events,
        collect(&mut Run::new(&scalar.plan).unwrap(), &mut scalar.prepare().unwrap(), 2025)
    );
}

struct Fixed(f64);

impl RenewalLaw for Fixed {
    fn configuration(&self) -> [u8; 32] {
        let mut key = [0; 32];

        key[..8].copy_from_slice(&self.0.to_le_bytes());

        key
    }

    fn name(&self) -> &str {
        "fixed"
    }

    fn version(&self) -> u32 {
        1
    }

    fn threshold(&self, _: f64, _: u64) -> Result<f64, Fault> {
        Ok(self.0)
    }
}

fn renewal(source: &str) -> Simulation {
    let mut j = job();

    j.economy
        .as_mut()
        .unwrap()
        .clocks
        .adapters
        .insert(PROCESS.into(), Adapter { name: "fixed".into(), version: 1 });

    compile(&source.replace("Intensity(", "Renewal(").replace("count 4", "count 1"), j).unwrap()
}

#[test]
fn residual_at_discontinuity_veto_restore_and_grid_tie() {
    let sim = renewal(SOURCE);
    let p = &sim.plan;

    assert!(matches!(Run::new(p),Err(e) if e.fault==Fault::Provider));

    let mut vm = sim.prepare().unwrap();
    let law = Fixed(2.);
    let mut run = Run::with_adapters(p, &[], &[&law], p.realisation).unwrap();

    run.advance(2499, &mut vm).unwrap();
    assert_eq!(run.pending(), 0);
    assert_eq!(run.step(2500, &mut vm).unwrap(), Progress::Prefix(2500));

    let before = run.checkpoint().unwrap();
    let err = run.try_step(2500, &mut vm, |_| Err(Fault::Cancellation)).unwrap_err();

    assert_eq!(err.fault, Fault::Cancellation);
    assert_eq!(run.checkpoint().unwrap(), before);

    assert!(matches!(
        Run::restore_with_adapters(p, &before, &[], &[&Fixed(1.)]),
        Err(e) if e.fault == Fault::Revision
    ));

    let mut other = Run::restore_with_adapters(p, &before, &[], &[&law]).unwrap();
    let events = collect(&mut run, &mut vm, 3525);

    assert_eq!(events.iter().map(|e| e.at.tick).collect::<Vec<_>>(), [2500, 2525, 3500, 3525]);
    assert_eq!(events, collect(&mut other, &mut vm, 3525));
}

#[test]
fn parked_residual_and_tied_rate_edit() {
    let src = SOURCE.replace(TIMER, "at 00:00").replace(
        "process orders",
        "
        every 60 seconds after 2 seconds { next pace = 0.0; }
        every 60 seconds after 4 seconds { next pace = 2.0; }
        process orders",
    );

    let sim = renewal(&src);
    let p = &sim.plan;

    for (law, expected) in [(Fixed(2.), vec![4525]), (Fixed(1.), vec![2025, 4525])] {
        let mut run = Run::with_adapters(p, &[], &[&law], p.realisation).unwrap();
        let events = collect(&mut run, &mut sim.prepare().unwrap(), 4525);

        assert_eq!(
            events
                .iter()
                .filter(|e| !e.fields.is_empty())
                .map(|e| e.at.tick)
                .collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn budget_and_write_conflict_rollback() {
    let mut j = replay(&[0, 0]);

    j.economy.as_mut().unwrap().clocks.burst_limit = Some(1);

    let sim = compile(&listed(), j).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();
    let before = run.checkpoint().unwrap();

    assert_eq!(run.advance(1, &mut sim.prepare().unwrap()).unwrap_err().fault, Fault::Exhausted);
    assert_eq!(before, run.checkpoint().unwrap());

    let sim = compile(
        &listed().replace("send report", "next pace = 0.0; send report"),
        replay(&[1, 1]),
    )
    .unwrap();

    let mut run = Run::new(&sim.plan).unwrap();

    assert_eq!(run.advance(1, &mut sim.prepare().unwrap()).unwrap_err().fault, Fault::Conflict);
    assert_eq!(run.state(), &[Value::Real(0.5); 4]);
}

#[test]
fn reject_off_grid_malformed_or_unbound_clocks() {
    for src in [
        SOURCE.replace("25 milliseconds", "25 microseconds"),
        SOURCE.replace("2 seconds", "0 seconds"),
        SOURCE.replace("per_second(pace)", "pace"),
        SOURCE.replace("0.75) independent", "0.75) shared common"),
        listed(),
    ] {
        assert!(compile(&src, job()).is_err(), "{src}");
    }

    assert!(compile(SOURCE, selected(serde_json::json!({"max_error_ns":999999}))).is_err());
    assert!(compile(&listed(), replay(&[2, 1])).is_err());

    let sim = compile(&SOURCE.replace("per_second(pace)", "per_second(-1.0)"), job()).unwrap();

    assert_eq!(
        Run::new(&sim.plan)
            .unwrap()
            .advance(0, &mut sim.prepare().unwrap())
            .unwrap_err()
            .fault,
        Fault::Numerical
    );
}

#[test]
fn pinned_leap_day_gap_fold_and_exclusive_stop() {
    let src = listed().replace(TIMER, "at 02:30").replace("count 4", "count 1");

    // UTC seconds at the start of 2024-02-29 and the two European clock changes.
    let day = 1_709_164_800u64;
    let fold = 1_729_987_200u64;

    let j = |resolution: &str, stop: u64| {
        selected(serde_json::json!({
            "replay":{(PROCESS):[]},
            "civil":{"traders.trading.02:30":{"dates":[
                {"midnight":day,"offsets":[3600]},
                {"midnight":fold,"offsets":[7200,3600]}
            ],"resolution":resolution}},
            "stop_before":{"traders.trading.02:30":stop}
        }))
    };

    let end = (fold + 9000) * 1000;

    for (resolution, stop, extra) in [
        ("Earlier", end, Some(1800)),
        ("Later", end, Some(5400)),
        ("Skip", end, None),
        ("Earlier", (fold + 1800) * 1000, None),
    ] {
        let sim = compile(&src, j(resolution, stop)).unwrap();
        let ticks = collect(&mut Run::new(&sim.plan).unwrap(), &mut sim.prepare().unwrap(), end);
        let mut expected = vec![(day + 5400) * 1000];

        if let Some(seconds) = extra {
            expected.push((fold + seconds) * 1000);
        }

        assert_eq!(ticks.iter().map(|e| e.at.tick).collect::<Vec<_>>(), expected);
    }

    assert!(compile(&src, j("Reject", end)).is_err());

    let mut gap = j("Earlier", end);
    let civil = gap.economy.as_mut().unwrap().clocks.civil.values_mut().next().unwrap();

    civil.dates[1].midnight = 1_711_843_200;
    civil.dates[1].offsets.clear();
    assert!(compile(&src, gap).is_err());

    let src = src.replace("at 02:30", "every 24 hours after 90 minutes");
    let mut regular = replay(&[]);

    regular.scenario.start = day * 1000;

    let sim = compile(&src, regular).unwrap();

    let events = collect(
        &mut Run::new(&sim.plan).unwrap(),
        &mut sim.prepare().unwrap(),
        (day + 86400 + 5400) * 1000,
    );

    assert_eq!(
        events.iter().map(|e| e.at.tick).collect::<Vec<_>>(),
        [(day + 5400) * 1000, (day + 86400 + 5400) * 1000]
    );
}

#[test]
fn shared_jump_marks_and_scalar_control() {
    let src = SOURCE
        .replace(LAW, "Intensity(rate = per_second(4.0)) shared news")
        .replace(
            "sample small:",
            "sample high: bool = bernoulli(p = 0.4) shared news;\n        sample small:",
        )
        .replace("Report { lots = lots }", "Report { lots = if high then 2 else 1 }");

    let sim = compile(&src, job()).unwrap();
    let events = collect(&mut Run::new(&sim.plan).unwrap(), &mut sim.prepare().unwrap(), 100000);
    let scalar = compile(&src, selected(serde_json::json!({"scalar":true}))).unwrap();

    assert_eq!(
        events,
        collect(&mut Run::new(&scalar.plan).unwrap(), &mut scalar.prepare().unwrap(), 100000)
    );

    let reports = events.iter().filter(|e| !e.fields.is_empty()).collect::<Vec<_>>();

    assert!((1200..2000).contains(&reports.len()));

    let mut high = 0;

    for group in reports.chunks(4) {
        assert_eq!(group.len(), 4);
        assert!(group.iter().all(|e| e.at == group[0].at && e.fields == group[0].fields));
        high += usize::from(group[0].fields.get(0) == Some(Value::Int(2)));
    }

    assert!((100..220).contains(&high));
}

#[test]
fn independent_arrivals_and_conditional_sizes() {
    let src = SOURCE.replace("Report { lots = lots }", "Report { lots = if small then lots else lots + 10 }");
    let sim = compile(&src, job()).unwrap();
    let events = collect(&mut Run::new(&sim.plan).unwrap(), &mut sim.prepare().unwrap(), 500000);
    let mut histogram = [0usize; 19];
    let mut first = std::collections::BTreeMap::new();

    for e in events {
        if let Some(Value::Int(lots)) = e.fields.get(0) {
            first.entry(e.route).or_insert(e.at.tick);
            histogram[lots as usize] += 1;
        }
    }

    assert_eq!(first.values().collect::<std::collections::BTreeSet<_>>().len(), 4);
    assert!((3700..4300).contains(&histogram.iter().sum::<usize>()));
    assert!(histogram[1..3].iter().all(|n| (1300..1700).contains(n)));
    assert_eq!(&histogram[3..11], &[0; 8]);
    assert!(histogram[11..].iter().all(|n| (75..175).contains(n)));
}

#[test]
fn overshoot_survives_multiple_arrivals_per_tick() {
    let sim = renewal(&SOURCE.replace("per_second(pace)", "per_second(2500.0)"));
    let p = &sim.plan;
    let mut run = Run::with_adapters(p, &[], &[&Fixed(1.)], p.realisation).unwrap();
    let events = collect(&mut run, &mut sim.prepare().unwrap(), 4);

    assert_eq!(
        events.iter().map(|e| e.at.tick).collect::<Vec<_>>(),
        [0, 1, 1, 2, 2, 2, 3, 3, 4, 4, 4]
    );

    assert!(events.iter().all(|e| e.at.batch == 0));
}

#[test]
fn posted_equity_changes_the_dependent_clock() {
    let source = include_str!("../../../docs/language/examples/turns.mr").replace(
        "on turn: Turn",
        "
            state signals: int = 0;
            def capacity: real = if balance >= 9 then 1.0 else 0.0;
            process alerts: Renewal(rate = per_second(capacity)) independent;
            on alert from alerts { next signals = signals + 1; }
            on turn: Turn",
    );

    let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "circulation.mr", source).unwrap();
    let site = doc.span(0..6).unwrap();
    let mut job: Job = serde_json::from_str(include_str!("../../../examples/dynamics/turns.json")).unwrap();

    for actor in ["firm", "family"] {
        job.economy
            .as_mut()
            .unwrap()
            .clocks
            .adapters
            .insert(format!("{actor}.pay.alerts"), Adapter { name: "fixed".into(), version: 1 });
    }

    let sim = Workspace::standard()
        .update(doc)
        .unwrap()
        .simulation("circulation", job, site)
        .unwrap();

    let p = &sim.plan;
    let mut vm = sim.prepare().unwrap();
    let mut run = Run::with_adapters(p, &[], &[&Fixed(2.)], p.realisation).unwrap();

    // The first payment lowers the firm's equity from 10 to 7, so no alert.
    run.advance(2, &mut vm).unwrap();
    assert_eq!(run.balances().iter().sum::<i64>(), 1000);
    assert!(!run.state().contains(&Value::Int(2)));
    assert_eq!(run.last_batch().unwrap().tick, 0);
}

#[test]
fn empty_population_no_wakeups_and_guarded_marks() {
    let sim = compile(&SOURCE.replace("count 4", "count 0"), job()).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();

    run.advance(10000, &mut sim.prepare().unwrap()).unwrap();
    assert!(run.last_batch().is_none());

    let src = listed().replace(
        "sample small:",
        r#"when (false)
        {
            sample invalid: int = uniform_int(low = 8, high = 1) independent;

            send report = Report { lots = invalid };
        }

        sample small:"#,
    );

    let sim = compile(&src, replay(&[0])).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();

    run.advance(0, &mut sim.prepare().unwrap()).unwrap();
    assert_eq!(run.pending(), 4);
}

#[test]
fn exact_subsecond_responses_and_zero_delay_limit() {
    for d in ["25000 microseconds", "25000000 nanoseconds"] {
        let sim = compile(&listed().replace("25 milliseconds", d), replay(&[5])).unwrap();
        let mut run = Run::new(&sim.plan).unwrap();

        run.advance(30, &mut sim.prepare().unwrap()).unwrap();
        assert_eq!(run.last_batch().unwrap().tick, 30);
    }

    let src = listed()
        .replace("on update: Report", "out event echo: Report; on update: Report")
        .replace("check valid;", "check valid; send echo = Report { lots = update.lots };")
        .replace(
            "delay 25 milliseconds;",
            "; link loopback: venue.tape.echo -> venue.tape.update;",
        );

    let sim = compile(&src, replay(&[1])).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();

    assert_eq!(run.advance(1, &mut sim.prepare().unwrap()).unwrap_err().fault, Fault::Feedback);
    assert_eq!(run.last_batch().unwrap().batch, 15);
}

#[test]
fn decimal_grid_tie_and_duplicate_periods() {
    let sim = renewal(&SOURCE.replace("per_second(pace)", "per_second(100.0)"));
    let p = &sim.plan;
    let mut run = Run::with_adapters(p, &[], &[&Fixed(29.)], p.realisation).unwrap();
    let events = collect(&mut run, &mut sim.prepare().unwrap(), 315);

    assert_eq!(events.iter().map(|e| e.at.tick).collect::<Vec<_>>(), [0, 290, 315]);

    let src = listed().replace(
        "process orders",
        "every 2 seconds after 0 seconds { send report = Report { lots = 1 }; } process orders",
    );

    let sim = compile(&src, replay(&[])).unwrap();
    let mut run = Run::new(&sim.plan).unwrap();

    run.advance(0, &mut sim.prepare().unwrap()).unwrap();
    assert_eq!(run.pending(), 4);
    assert_eq!(run.state(), &[Value::Real(0.5); 4]);
}

#[test]
fn infer_one_grid_from_link_latency_and_population_clocks() {
    let source = SOURCE
        .replace("event Report", "using std.finance;\n\nunit Coin: Currency(2);\n\nevent Report")
        .replace("every 2 seconds after 0 seconds", "every 10 milliseconds after 2 milliseconds");

    let text = format!(
        "{source}
        expt Market {{
            using Session;
            bind calendar = Calendar(year = 2025, currency = Coin, period = 24 hours);
        }}"
    );

    let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "arrivals.mr", text).unwrap();
    let site = doc.span(0..6).unwrap();
    let w = Workspace::standard().update(doc).unwrap();
    let result = w.deployment("arrivals", Some("Market"), site).unwrap().unwrap();

    // The timer alone needs 500 Hz. The 25 ms link additionally needs 40 Hz.
    assert_eq!(result.job.scenario.ticks_per_second, 1000);
}
