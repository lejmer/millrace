use super::*;
use millrace::dynamics::{Quantization, TimeChange};

fn clock(process: usize) -> TimeChange {
    TimeChange {
        process,
        ticks_per_unit: 256,
        quantization: Quantization::Exact,
    }
}

fn subordinated() -> ScenarioIr {
    let mut s = scene();

    let mut price = process(
        Dynamics::Levy {
            drift: 2.,
            volatility: 0.25,
            cutoff: 0.,
            small_variance: 0.,
            gaussian_tail: false,
        },
        Method::Increments,
    );

    price.driver = Some(0);
    price.clock = Some(clock(1));

    let mut activity = process(Dynamics::Affine { intercept: 0., slope: 0. }, Method::Linear);

    activity.key = 200;
    s.processes = vec![price, activity];
    s.drivers.push(driver(8, Law::Levy));

    s
}

#[test]
fn feedback_changes_the_next_interval_and_plateaux_consume_no_innovation() {
    let mut s = subordinated();

    s.routes.push(route(
        "Activity",
        vec![
            EffectIr::Rate {
                process: 1,
                value: ReadIr::Literal(Value::Real(2.)),
            }
            .into(),
        ],
    ));

    s.events.push(event(1, 0, 128));

    let path = Path::new(&s.drivers[0], s.realisation, 256).unwrap();
    let plan = compile_scenario(s).unwrap();
    let mut run = Run::new(&plan).unwrap();

    run.advance(128, &mut ()).unwrap();
    assert_eq!(run.process(0), Some(0.));
    assert_eq!(run.inbox(0, 0).unwrap()[0].at, Time::new(128, 0));

    let mut resumed = Run::restore(&plan, &run.checkpoint().unwrap()).unwrap();

    run.advance(256, &mut ()).unwrap();
    resumed.advance(256, &mut ()).unwrap();
    assert_eq!(resumed.process(0), run.process(0));
    assert_eq!(run.process(1), Some(1.));

    let expected = 2. + 0.25 * path.increment(Increment::Brownian, 0, 256).unwrap();

    assert_eq!(run.process(0), Some(expected));
}

#[test]
fn operational_time_can_jump_and_the_joint_path_survives_refinement() {
    for gamma in [false, true] {
        let mut s = subordinated();
        let activity = &mut s.processes[1];

        activity.driver = Some(1);
        activity.method = Method::Increments;

        let law = if gamma {
            activity.dynamics = Dynamics::Gamma { activity: 5., scale: 0.5 };
            s.processes[0].clock.as_mut().unwrap().quantization = Quantization::Floor;

            Law::Gamma { activity: 5., scale: 0.5 }
        } else {
            activity.dynamics = Dynamics::CompoundPoisson { intensity: 12., jump: 0.5, drift: 0. };

            Law::Poisson { mean: 12. }
        };

        s.drivers.push(driver(19, law));

        let path = Path::new(&s.drivers[0], s.realisation, 256).unwrap();
        let plan = compile_scenario(s).unwrap();
        let mut run = Run::new(&plan).unwrap();
        let mut split = Run::new(&plan).unwrap();

        run.advance(256, &mut ()).unwrap();
        split.advance(71, &mut ()).unwrap();
        split.advance(256, &mut ()).unwrap();

        let units = (run.process(1).unwrap() * 256.).floor() as u64;

        assert!(units > 0);

        let expected = 2. * (units as f64 / 256.) + 0.25 * path.increment(Increment::Brownian, 0, units).unwrap();

        assert_eq!(run.process(0), Some(expected));
        assert!((split.process(0).unwrap() - expected).abs() < 1e-12);
    }
}

#[test]
fn refuse_clock_cycles_decreases_mixed_grids_and_silent_rounding() {
    let mut s = subordinated();

    s.processes[0].clock = Some(clock(0));
    assert!(compile_scenario(s).is_err());

    let mut s = subordinated();

    s.processes[1].dynamics = Dynamics::Affine { intercept: -1., slope: 0. };
    assert!(compile_scenario(s).is_err());

    let mut s = subordinated();
    let mut other = s.processes[0].clone();

    other.key = 300;
    other.clock = None;
    s.processes.push(other);
    assert!(compile_scenario(s).is_err());

    let mut exact = clock(1);

    exact.ticks_per_unit = 10;
    assert_eq!(exact.coordinate(0.1), None);
    exact.quantization = Quantization::Floor;

    // 0.3 is represented just below three tenths.
    assert_eq!(exact.coordinate(0.3), Some(2));
    assert_eq!(exact.coordinate(f64::from_bits(1)), Some(0));
    assert_eq!(exact.coordinate(f64::MAX), None);
    assert_eq!(exact.coordinate(-0.1), None);

    let mut s = subordinated();

    s.processes[1].dynamics = Dynamics::Affine { intercept: 0.5, slope: 0. };

    let plan = compile_scenario(s).unwrap();
    let mut run = Run::new(&plan).unwrap();

    assert_eq!(run.advance(1, &mut ()).unwrap_err().fault, Fault::InvalidTime);
    assert_eq!(run.tick(), 0);
    assert_eq!(run.process(1), Some(0.));
}
