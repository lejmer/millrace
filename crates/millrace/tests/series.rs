#[path = "../examples/dynamics/scenario.rs"]
#[allow(dead_code)]
mod scenario;

use millrace::{
    dynamics::{Commit, Fault, Kind, Progress, Run, ScenarioIr, Value, compile_scenario},
    series::{Plan, SeriesIr},
};

fn releases() -> ScenarioIr {
    let mut route = scenario::route("Report", 0, 1, vec![]);

    route.fields = vec![Kind::Int];
    route.validity = Some(3);

    let events = [(7, 1, 10), (14, 2, 12), (15, 3, 14)]
        .into_iter()
        .map(|(tick, rev, value)| {
            let mut d = scenario::delivery(rev, 0, tick);

            d.occurred = 2;
            d.occurrence = 12;
            d.revision = rev;
            d.fields = [Value::Int(value)].into_iter().collect();

            d
        })
        .collect();

    ScenarioIr {
        actors: vec!["Publisher".into(), "Consumer".into()],
        revision: 1,
        ticks_per_second: 1,
        batch_limit: 16,
        work_limit: 1000,
        routes: vec![route],
        events,
        ..Default::default()
    }
}

fn spec() -> SeriesIr {
    serde_json::from_str(
        r#"{"arm":"forecast","period":5,"requests":[
        {"name":"print","source":{"Observation":{"route":0,"field":0}},"audience":{"Actor":1}},
        {"name":"count","source":{"Deliveries":0}}
    ]}"#,
    )
    .unwrap()
}

#[test]
fn series_names_have_no_byte_quota() {
    let plan = compile_scenario(releases()).unwrap();
    let mut request = spec();

    request.arm = "forecast".repeat(100);
    request.requests[0].name = "observation".repeat(100);
    Plan::bind(&plan, request).unwrap();
}

#[test]
fn revisions_have_availability_time_and_no_retroactive_effect() {
    let p = compile_scenario(releases()).unwrap();
    let grid = Plan::bind(&p, spec()).unwrap();
    let mut run = Run::new(&p).unwrap();
    let mut c = Commit::new(true);
    let mut stream = grid.stream(&run, false).unwrap();
    let mut rows = vec![];

    loop {
        let step = run.step_into(26, &mut (), &mut c).unwrap();

        stream
            .observe(&run, step, &c, &mut |s| {
                rows.push(s);

                Ok::<_, ()>(())
            })
            .unwrap();

        if step == Progress::Complete {
            break;
        }
    }

    assert_eq!(rows.len(), 10);

    assert_eq!(
        rows.iter().step_by(2).map(|s| s.value).collect::<Vec<_>>(),
        [None, Some(Value::Int(10)), Some(Value::Int(12)), None, None]
    );

    for (i, (tick, revision)) in [(7, 1), (14, 2), (15, 3)].into_iter().enumerate() {
        let w = rows[2 * i + 2].witness.unwrap();

        assert_eq!((w.occurred, w.visible.tick, w.occurrence, w.revision), (2, tick, 12, revision));
    }

    assert_eq!(rows[1].value, Some(Value::Int(0)));
    assert_eq!(rows[7].value, Some(Value::Int(1)));
    assert_eq!(rows[8].witness, None);
    assert_eq!(stream.coverage().next, 5);
}

#[test]
fn reject_invalid_and_unauthorised_requests_at_binding() {
    let p = compile_scenario(releases()).unwrap();
    let mut ir = spec();

    ir.period = 0;
    assert!(matches!(Plan::bind(&p, ir), Err(Fault::InvalidTime)));

    let mut ir = spec();

    ir.requests[0].audience = millrace::series::Audience::Actor(0);
    assert!(matches!(Plan::bind(&p, ir), Err(Fault::Access)));

    let mut ir = spec();

    ir.requests[0].expected = Some(Kind::Money(1));
    assert!(matches!(Plan::bind(&p, ir), Err(Fault::Type)));

    let mut ir = spec();

    ir.requests[0].source = millrace::series::Source::Observation { route: 0, field: 1 };
    assert!(matches!(Plan::bind(&p, ir), Err(Fault::Missing)));
}

#[test]
fn output_failure_never_commits_or_reschedules_work() {
    let p = compile_scenario(releases()).unwrap();
    let mut r = Run::new(&p).unwrap();
    let mut c = Commit::new(true);
    let grid = Plan::bind(&p, spec()).unwrap();
    let mut stream = grid.stream(&r, false).unwrap();
    let progress = r.step_into(24, &mut (), &mut c).unwrap();
    let before = r.checkpoint().unwrap();

    assert!(stream.observe(&r, progress, &c, &mut |_| Err("disconnect")).is_err());
    assert!(stream.checkpoint(&r).is_err());
    assert_eq!(r.checkpoint().unwrap(), before);
    r.advance(24, &mut ()).unwrap();

    let mut control = Run::new(&p).unwrap();

    control.advance(24, &mut ()).unwrap();
    assert_eq!(r.checkpoint().unwrap(), control.checkpoint().unwrap());
}

#[test]
fn reducer_checkpoint_keeps_pending_release_and_rejects_rebinding() {
    let p = compile_scenario(releases()).unwrap();
    let grid = Plan::bind(&p, spec()).unwrap();
    let mut run = Run::new(&p).unwrap();
    let mut c = Commit::new(true);
    let mut stream = grid.stream(&run, false).unwrap();

    loop {
        let progress = run.step_into(24, &mut (), &mut c).unwrap();

        stream.observe(&run, progress, &c, &mut |_| Ok::<_, ()>(())).unwrap();

        if matches!(progress, Progress::Batch(_)) {
            break;
        }
    }

    let bytes = stream.checkpoint(&run).unwrap();
    let restore = |b: &[u8]| Run::restore(&p, b);

    let (mut resumed, mut reader) = grid.restore(&bytes, restore).unwrap();

    assert_eq!(reader.coverage().first, 1);

    let step = resumed.step_into(24, &mut (), &mut c).unwrap();
    let mut seen = vec![];

    reader
        .observe(&resumed, step, &c, &mut |s| {
            seen.push(s.value);

            Ok::<_, ()>(())
        })
        .unwrap();

    assert_eq!(seen, [Some(Value::Int(10)), Some(Value::Int(1))]);

    let mut other = spec();

    other.period = 6;
    assert!(Plan::bind(&p, other).unwrap().restore(&bytes, restore).is_err());

    let mut broken = bytes;
    let n = broken.len();

    broken[n - 50] ^= 1;
    assert!(grid.restore(&broken, restore).is_err());
}

#[test]
fn simultaneous_publications_need_explicit_precedence() {
    let mut scenario = releases();

    scenario.events[1].at = scenario.events[0].at;
    scenario.events[1].occurrence = 13;

    let p = compile_scenario(scenario).unwrap();
    let grid = Plan::bind(&p, spec()).unwrap();
    let mut run = Run::new(&p).unwrap();
    let mut batch = Commit::new(true);
    let mut stream = grid.stream(&run, false).unwrap();

    loop {
        let progress = run.step_into(9, &mut (), &mut batch).unwrap();
        let result = stream.observe(&run, progress, &batch, &mut |_| Ok::<_, ()>(()));

        if progress == Progress::Complete {
            assert!(matches!(result, Err(millrace::series::Error::Invalid(Fault::Ordering))));
            break;
        }

        result.unwrap();
    }
}
