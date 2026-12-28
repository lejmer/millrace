use super::*;
use millrace::{
    dynamics::Kind,
    hybrid::{Feed, Field, Rejection, compile},
};
use millrace_core::ColumnId;
use millrace_data::{Column, Fact, Key, Snapshot, Source, Values};
use millrace_symbols::{Domain, Type, time::Frequency};

fn decimal() -> Type {
    Type::Number(Domain::Rational, Default::default())
}

fn prices(revision: i64) -> Snapshot {
    let key = Key { entity: 11, event: 0, sequence: 7 };

    Snapshot::prepare(
        Source(9),
        [1; 32],
        vec![
            Fact { key, available: Time::new(0, 0), revision: 0 },
            Fact { key, available: Time::new(2, 0), revision: 1 },
            Fact {
                key: Key { event: 5, ..key },
                available: Time::new(6, 0),
                revision: 0,
            },
        ],
        vec![Column {
            id: ColumnId(1),
            ty: decimal(),
            nulls: None,
            values: Values::Decimal { coefficients: vec![200, revision, 900], scale: 2 },
        }],
        &|| false,
    )
    .unwrap()
}

fn grant(_: Source, fact: Fact) -> Option<Time> {
    Some(if fact.revision == 1 {
        Time::new(3, 1)
    } else {
        fact.available
    })
}

fn source<'a>(snapshot: &'a Snapshot, fields: &'a [Field]) -> Feed<'a> {
    Feed {
        snapshot,
        fields,
        frequency: Frequency::from_step(millrace::Rational::new(1, 256).unwrap()).unwrap(),
        access: &grant,
        authority: [2; 32],
        entity: 11,
        events: 0..10,
        deliveries: Time::new(0, 0)..Time::new(6, 0),
        route: 0,
    }
}

fn published() -> ScenarioIr {
    let mut s = scene();
    let mut observation = route("Published", vec![EffectIr::Rate { process: 0, value: ReadIr::Field(0) }.into()]);

    observation.fields.push(Kind::Real);
    s.routes.push(observation);

    s.processes
        .push(process(Dynamics::Affine { intercept: 0., slope: 0. }, Method::Linear));

    s
}

fn fields() -> [Field; 1] {
    [Field {
        column: ColumnId(1),
        ty: decimal(),
        approximate: true,
    }]
}

#[test]
fn authorised_corrections_split_integration_only_at_delivery() {
    let data = prices(400);
    let columns = fields();
    let feed = || source(&data, &columns);
    let plan = compile(published(), &[feed()], 3, &|| false).unwrap();

    assert_eq!(plan.events.len(), 2);
    assert_eq!(plan.events[0].occurrence, plan.events[1].occurrence);
    assert_eq!(plan.events[1].at, Time::new(3, 1));
    assert_ne!(plan.events[0].id, plan.events[1].id);

    let mut run = Run::new(&plan).unwrap();

    run.advance(2, &mut ()).unwrap();
    assert_eq!(run.process(0), Some(4. / 256.));

    let image = run.checkpoint().unwrap();

    run.advance(8, &mut ()).unwrap();
    assert_eq!(run.process(0), Some((3. * 2. + 5. * 4.) / 256.));

    // Both pins matter even when the admitted payloads agree.
    let other = prices(400);
    let mut updated = source(&other, &columns);

    updated.authority = [3; 32];

    let stale = compile(published(), &[updated], 3, &|| false).unwrap();

    assert_eq!(Run::restore(&stale, &image).err().unwrap().fault, Fault::Revision);

    let changed = prices(800);
    let stale = compile(published(), &[source(&changed, &columns)], 3, &|| false).unwrap();

    assert_eq!(Run::restore(&stale, &image).err().unwrap().fault, Fault::Revision);

    let mut a = feed();

    a.deliveries.end = Time::new(3, 1);

    let mut b = feed();

    b.deliveries.start = Time::new(3, 1);

    let split = compile(published(), &[b, a], 6, &|| false).unwrap();

    assert_eq!(&*plan.events, &*split.events);
}

#[test]
fn reject_gaps_conflicts_withheld_rows_budgets_and_lossy_projection() {
    let data = prices(400);
    let mut columns = fields();
    let feed = || source(&data, &columns);

    let fault = |feeds: &[Feed<'_>]| match compile(published(), feeds, 10, &|| false) {
        Err(Rejection::Binding { fault, .. }) => fault,
        _ => panic!("expected a binding diagnostic"),
    };

    assert_eq!(fault(&[feed(), feed()]), Fault::Conflict);

    let mut late = feed();

    late.deliveries.start = Time::new(7, 0);
    late.deliveries.end = Time::new(10, 0);
    assert_eq!(fault(&[feed(), late]), Fault::Missing);

    let mut withheld = feed();

    withheld.access = &|_, _| None;
    assert_eq!(fault(&[withheld]), Fault::Missing);

    assert!(matches!(
        compile(published(), &[feed()], 2, &|| false),
        Err(Rejection::Data(millrace_data::Error::Limit))
    ));

    assert!(matches!(
        compile(published(), &[feed()], 3, &|| true),
        Err(Rejection::Data(millrace_data::Error::Cancelled))
    ));

    columns[0].approximate = false;
    assert_eq!(fault(&[source(&data, &columns)]), Fault::Type);
}

#[test]
fn stochastic_and_history_dependent_trials_replay_across_releases() {
    let data = prices(400);
    let columns = fields();
    let mut s = published();
    let mut delay = process(Dynamics::Custom { law: 8, version: 1 }, Delay.interpretation().method);

    delay.integral = Integral::Custom(7);
    delay.initial = 1.;
    delay.key = 101;
    delay.max_step = 1;
    s.processes.push(delay);

    for (law, dynamics, method, integral) in [
        (
            NORMAL,
            Dynamics::Diffusion { drift: 0., volatility: 0.25, geometric: false },
            Method::EulerMaruyama,
            Integral::Ito,
        ),
        (
            Law::Poisson { mean: 7. },
            Dynamics::CompoundPoisson { intensity: 7., jump: 1., drift: 0. },
            Method::Increments,
            Integral::Pathwise,
        ),
        (
            Law::Levy,
            Dynamics::Levy {
                drift: 0.1,
                volatility: 0.,
                cutoff: 0.1,
                small_variance: 0.05,
                gaussian_tail: true,
            },
            Method::Increments,
            Integral::Pathwise,
        ),
    ] {
        let mut p = process(dynamics, method);

        p.key += s.processes.len() as u64;
        p.integral = integral;
        p.driver = Some(s.drivers.len() as u32);
        p.tolerance = 0.5;

        if matches!(law, Law::Levy) {
            p.jumps.push(JumpBin { key: 8, size: -0.5, intensity: 4. });
        }

        s.drivers.push(driver(p.key, law));
        s.processes.push(p);
    }

    let plan = compile(s, &[source(&data, &columns)], 3, &|| false).unwrap();
    let mut control = Run::with_laws(&plan, &[&Delay]).unwrap();

    control.advance(8, &mut ()).unwrap();

    let mut retry = Run::with_laws(&plan, &[&Delay]).unwrap();

    while !retry.complete_through(8) {
        let cut = retry.checkpoint().unwrap();

        assert_eq!(
            retry.try_step(8, &mut (), |_| Err(Fault::Cancellation)).unwrap_err().fault,
            Fault::Cancellation
        );

        assert_eq!(retry.checkpoint().unwrap(), cut);
        retry = Run::restore_with_laws(&plan, &cut, &[&Delay]).unwrap();
        retry.step(8, &mut ()).unwrap();
    }

    assert_eq!(retry.checkpoint().unwrap(), control.checkpoint().unwrap());
}

fn handoff(through: u64) -> ScenarioIr {
    let mut s = published();

    s.routes[0].actions[0].effect = EffectIr::Observe { process: 0, value: ReadIr::Field(0), through };
    s.processes[0].dynamics = Dynamics::Affine { intercept: 1., slope: 0. };

    s
}

#[test]
fn observed_levels_are_held_through_the_boundary_then_evolve_once() {
    let data = prices(400);
    let columns = fields();

    for through in [3, 4, 8] {
        let plan = compile(handoff(through), &[source(&data, &columns)], 3, &|| false).unwrap();
        let mut control = Run::new(&plan).unwrap();

        control.advance(8, &mut ()).unwrap();
        assert_eq!(control.process(0), Some(4. + (8 - through) as f64 / 256.));

        assert_eq!(
            control
                .trace()
                .iter()
                .filter(|r| matches!(r.outcome, Outcome::Observed(..)))
                .count(),
            2
        );

        let mut run = Run::new(&plan).unwrap();

        while !run.complete_through(8) {
            let image = run.checkpoint().unwrap();

            run = Run::restore(&plan, &image).unwrap();
            run.step(8, &mut ()).unwrap();

            if run.tick() <= through {
                let latest = if run.last_batch() == Some(Time::new(3, 1)) {
                    4.
                } else {
                    2.
                };

                assert_eq!(run.process(0), Some(latest));
                assert_eq!(run.evidence().coordinate_trials, 0);
            }
        }

        assert_eq!(control.checkpoint().unwrap(), run.checkpoint().unwrap());
    }

    assert!(
        matches!(compile(handoff(2),&[source(&data,&columns)],3,&||false),Err(Rejection::Scenario(f)) if f.fault == Fault::Late)
    );

    assert_eq!(compile_scenario(handoff(3)).unwrap_err().fault, Fault::Missing);
}

#[test]
fn continuation_uses_the_driver_increment_after_the_last_observed_tick() {
    let data = prices(400);
    let columns = fields();
    let mut s = handoff(3);

    let mut p = process(
        Dynamics::CompoundPoisson { intensity: 7., jump: 1., drift: 0. },
        Method::Increments,
    );

    p.driver = Some(0);
    s.processes[0] = p;
    s.drivers.push(driver(7, Law::Poisson { mean: 7. }));

    let path = Path::new(&s.drivers[0], s.realisation, 256).unwrap();
    let expected = path.increment(Increment::Count { intensity: 7. }, 3, 256).unwrap();
    let plan = compile(s, &[source(&data, &columns)], 3, &|| false).unwrap();
    let mut run = Run::new(&plan).unwrap();

    run.advance(256, &mut ()).unwrap();
    assert_eq!(run.process(0), Some(4. + expected));
}

#[test]
fn dormant_custom_law_retains_actual_observed_history() {
    let data = prices(400);
    let columns = fields();
    let mut s = handoff(1_000_000_000);
    let mut p = process(Dynamics::Custom { law: 8, version: 1 }, Delay.interpretation().method);

    p.integral = Integral::Custom(7);
    p.max_step = 1;
    s.processes[0] = p;
    s.work_limit = 10;

    let plan = compile(s, &[source(&data, &columns)], 3, &|| false).unwrap();
    let mut run = Run::with_laws(&plan, &[&Delay]).unwrap();

    run.advance(1_000_000_000, &mut ()).unwrap();
    assert_eq!(run.evidence().coordinate_trials, 0);

    let cut = run.checkpoint().unwrap();
    let mut fork = Run::restore_with_laws(&plan, &cut, &[&Delay]).unwrap();

    fork.advance(1_000_000_001, &mut ()).unwrap();
    assert_eq!(fork.process(0), Some(8.));
}
