use millrace::dynamics::{
    ActionIr, Address, Coupling, CustomLaw, Delivery, Direction, Driver, Dynamics, EffectIr, Fault, Guard, Increment,
    Integral, Interpretation, Intervention, JumpBin, Law, Method, Outcome, Path, Process, RandomError, ReadIr,
    Realisation, RouteIr, Run, ScenarioIr, Time, Trial, Value, compare, compile_scenario, sample,
};

#[path = "processes/publications.rs"]
mod publications;

fn driver(key: u64, law: Law) -> Driver {
    Driver {
        scope: 0,
        name: format!("d{key}"),
        owner: 0,
        key,
        version: 1,
        law,
        coupling: Coupling::Independent,
    }
}

const NORMAL: Law = Law::Normal { mean: 0.0, deviation: 1.0 };

fn process(dynamics: Dynamics, method: Method) -> Process {
    Process {
        key: 100,
        owner: 0,
        initial: 0.0,
        dynamics,
        method,
        integral: Integral::Pathwise,
        driver: None,
        tolerance: 1e-4,
        clock: None,
        max_step: 256,
        jumps: vec![],
        links: vec![],
        guard: None,
    }
}

fn route(name: &str, actions: Vec<ActionIr>) -> RouteIr {
    RouteIr {
        name: name.into(),
        source: 0,
        recipient: 0,
        event: name.into(),
        fields: vec![],
        validity: None,
        ordered: false,
        call: None,
        actions,
    }
}

fn event(id: u64, route: u32, tick: u64) -> Delivery {
    Delivery {
        id,
        occurrence: id,
        revision: 0,
        route,
        occurred: tick,
        at: Time::new(tick, 0),
        precedence: None,
        fields: Default::default(),
    }
}

fn scene() -> ScenarioIr {
    ScenarioIr {
        actors: vec!["Lab".into()],
        ticks_per_second: 256,
        batch_limit: 16,
        work_limit: 10000,
        ..ScenarioIr::default()
    }
}

fn guard(route: u32, level: f64) -> Guard {
    Guard {
        level,
        direction: Direction::Rising,
        inclusive: true,
        initially_active: false,
        rearm: false,
        route,
        batch: 0,
    }
}

#[test]
fn the_last_integer_tick_is_reachable_without_a_sentinel_collision() {
    let end = i64::MAX as u64;
    let last = Time::new(end, 0);

    assert_eq!(Time::new(end - 1, 0).after(1), Some(last));
    assert_eq!(last.after(1), None);

    let mut scenario = scene();

    scenario.start = end - 1;
    scenario.routes.push(route("Last", vec![]));
    scenario.events.push(event(1, 0, end));

    let plan = compile_scenario(scenario).unwrap();
    let mut run = Run::new(&plan).unwrap();

    run.advance(end, &mut ()).unwrap();
    assert_eq!(run.last_batch(), Some(last));

    let path = Path::new(&driver(0, NORMAL), Realisation::default(), 1).unwrap();

    assert!(path.increment(Increment::Brownian, end - 1, end).unwrap().is_finite());
}

#[test]
fn addressed_innovations_and_law_validation() {
    let a = Address { occurrence: 11, purpose: 0 };
    let root = Realisation::default();
    let mut x = driver(0, NORMAL);
    let mut y = driver(1, NORMAL);

    assert_ne!(sample(&x, root, a), sample(&y, root, a));
    x.coupling = Coupling::Shared(33);
    y.coupling = x.coupling;
    y.owner = 1;
    assert_eq!(sample(&x, root, a), sample(&y, root, a));

    let uniform = driver(2, Law::UniformOpen { lower: -f64::MAX, upper: f64::MAX });

    assert!(sample(&uniform, root, a).unwrap().is_finite());

    assert_eq!(
        sample(&driver(3, Law::UniformOpen { lower: 1., upper: 1f64.next_up() }), root, a),
        Err(RandomError::InvalidLaw)
    );

    let mut s = scene();

    s.actors.push("Consumer".into());
    s.drivers = vec![x, y, driver(9, Law::Unresolved)];

    let draw = |i| EffectIr::Record(ReadIr::Draw(i)).into();
    let mut consumer = route("Other", vec![draw(1)]);

    consumer.recipient = 1;
    s.routes = vec![route("One", vec![draw(0), draw(0)]), consumer];
    s.events = vec![event(4, 0, 0), Delivery { occurrence: 4, ..event(5, 1, 0) }];

    let p = compile_scenario(s.clone()).unwrap();
    let mut run = Run::new(&p).unwrap();
    let saved = run.checkpoint().unwrap();

    assert!(run.try_step(0, &mut (), |_| Err(Fault::Cancellation)).is_err());

    let mut retry = Run::restore(&p, &saved).unwrap();

    retry.advance(0, &mut ()).unwrap();
    run.advance(0, &mut ()).unwrap();
    assert_eq!(retry.trace(), run.trace());

    let draws: Vec<_> = run
        .trace()
        .iter()
        .filter_map(|r| {
            if let Outcome::Record(x) = r.outcome {
                Some(x)
            } else {
                None
            }
        })
        .collect();

    assert_eq!(draws, [draws[0]; 3]);
    s.routes[0].actions.push(draw(2));
    assert_eq!(compile_scenario(s).unwrap_err().fault, Fault::Unresolved);
}

#[test]
fn bridge_innovations_have_the_conditional_split_law() {
    let n = 2048;
    let mut moments = [0.; 6];
    let mut x = driver(11, NORMAL);
    let mut y = driver(12, NORMAL);

    x.coupling = Coupling::Gaussian { factor: 3, loading: 0.8 };
    y.coupling = Coupling::Gaussian { factor: 3, loading: -0.5 };

    for seed in 0..n {
        let root = Realisation { seed, ..Realisation::default() };
        let path = Path::new(&x, root, 256).unwrap();
        let other = Path::new(&y, root, 256).unwrap();
        let inc = |a, b| path.increment(Increment::Brownian, a, b).unwrap();
        let parent = inc(256, 512);
        let right = inc(320, 512);
        let left = inc(256, 320);

        assert!((left + right - parent).abs() < 2e-15);
        assert_eq!(inc(256, 512).to_bits(), parent.to_bits());

        let residual = (left - 0.25 * parent) / (0.25f64 * 0.75).sqrt();
        let z = other.increment(Increment::Brownian, 256, 512).unwrap();

        for (sum, v) in moments.iter_mut().zip([
            residual,
            residual * residual,
            parent * residual,
            parent * parent,
            left * right,
            parent * z,
        ]) {
            *sum += v;
        }
    }

    for (sum, target) in moments.into_iter().zip([0., 1., 0., 1., 0., -0.4]) {
        assert!((sum / n as f64 - target).abs() < 0.085, "{sum} vs {target}");
    }
}

#[test]
fn poisson_counts_above_the_old_cutoff_replay_and_split_exactly() {
    let mean = 2e13;
    let law = driver(0, Law::Poisson { mean });
    let root = Realisation::default();
    let path = Path::new(&law, root, 1).unwrap();
    let count = Increment::Count { intensity: mean };

    for start in [4, 1 << 60] {
        let whole = path.increment(count, start, start + 4).unwrap();
        let first = path.increment(count, start, start + 1).unwrap();
        let rest = path.increment(count, start + 1, start + 4).unwrap();

        assert_eq!(whole, first + rest);
        assert_eq!(whole.fract(), 0.);
    }

    let mut sum = 0.;
    let mut squares = 0.;

    for occurrence in 0..4096 {
        let address = Address { occurrence, purpose: 0 };
        let draw = sample(&law, root, address).unwrap();
        let z = (draw - mean) / mean.sqrt();

        assert_eq!(draw.fract(), 0.);
        sum += z;
        squares += z * z;
    }

    assert!((sum / 4096.).abs() < 0.08);
    assert!((squares / 4096. - 1.).abs() < 0.12);

    let tiny = driver(0, Law::Poisson { mean: 1e-30 });

    assert_eq!(sample(&tiny, root, Address { occurrence: 0, purpose: 0 }).unwrap(), 0.);
}

#[test]
fn jump_increments_and_compensated_measure() {
    for (law, kind, dynamics) in [
        (
            Law::Gamma { activity: 4., scale: 0.5 },
            Increment::Gamma { activity: 4., scale: 0.5 },
            Dynamics::Gamma { activity: 4., scale: 0.5 },
        ),
        (
            Law::Poisson { mean: 7. },
            Increment::Count { intensity: 7. },
            Dynamics::CompoundPoisson { intensity: 7., jump: 1., drift: 0. },
        ),
    ] {
        let mut s = scene();
        let mut p = process(dynamics, Method::Increments);

        p.driver = Some(0);
        s.drivers.push(driver(7, law));
        s.processes.push(p);

        let path = Path::new(&s.drivers[0], s.realisation, 256).unwrap();
        let parent = path.increment(kind, 0, 256).unwrap();

        assert_eq!(path.increment(kind, 0, 256).unwrap(), parent);
        assert!((parent - path.increment(kind, 0, 37).unwrap() - path.increment(kind, 37, 256).unwrap()).abs() < 1e-12);

        let plan = compile_scenario(s).unwrap();
        let mut run = Run::new(&plan).unwrap();

        run.advance(37, &mut ()).unwrap();
        run.advance(256, &mut ()).unwrap();
        assert!((run.process(0).unwrap() - parent).abs() < 1e-12);
    }

    let mut s = scene();

    let mut p = process(
        Dynamics::Levy {
            drift: 0.1,
            volatility: 0.0,
            cutoff: 0.1,
            small_variance: 0.05,
            gaussian_tail: true,
        },
        Method::Increments,
    );

    p.driver = Some(0);

    p.jumps = vec![
        JumpBin { key: 8, size: -0.5, intensity: 4. },
        JumpBin { key: 1, size: 2., intensity: 1. },
    ];

    s.drivers.push(driver(8, Law::Levy));
    s.processes.push(p);

    let a = compile_scenario(s.clone()).unwrap();

    s.processes[0].jumps.reverse();

    let b = compile_scenario(s).unwrap();

    assert_eq!(a.digest, b.digest);

    let mut run = Run::new(&a).unwrap();

    run.advance(256, &mut ()).unwrap();

    let path = Path::new(&a.drivers[0], a.realisation, 256).unwrap();
    let count = |key, intensity| path.component(key).increment(Increment::Count { intensity }, 0, 256).unwrap();
    let tail = 0.05f64.sqrt() * path.component(u64::MAX).increment(Increment::Brownian, 0, 256).unwrap();
    let control = 0.1 + tail + 2. * count(1, 1.) - 0.5 * (count(8, 4.) - 4.);

    assert_eq!(run.process(0), Some(control));
}

#[test]
fn changed_hazard_and_simultaneous_crossing() {
    let mut s = scene();

    s.ticks_per_second = 1;

    s.routes = vec![
        route("Arrival", vec![]),
        route(
            "Rate",
            vec![
                EffectIr::Intensity {
                    process: 0,
                    value: ReadIr::Literal(Value::Real(2. / 60.)),
                }
                .into(),
            ],
        ),
        route("Barrier", vec![]),
    ];

    s.events.push(event(1, 1, 60));

    let mut p = process(
        Dynamics::Hazard { intensity: 0.5 / 60., threshold: Some(1.5) },
        Method::IntegratedHazard,
    );

    p.guard = Some(guard(0, 0.));

    let mut q = process(Dynamics::Affine { intercept: 1., slope: 0. }, Method::Linear);

    q.guard = Some(guard(2, 90.));
    q.key = 200;
    s.processes = vec![p, q];

    let plan = compile_scenario(s).unwrap();
    let mut r = Run::new(&plan).unwrap();

    r.advance(60, &mut ()).unwrap();
    assert_eq!(r.process(0), Some(0.5));

    let mut r = Run::restore(&plan, &r.checkpoint().unwrap()).unwrap();

    r.advance(200, &mut ()).unwrap();

    for route in [0, 2] {
        let h = r.inbox(0, route).unwrap();

        assert_eq!(h.len(), 1);
        assert_eq!(h[0].at, Time::new(90, 0));
    }
}

struct Delay;

impl CustomLaw for Delay {
    fn configuration(&self) -> [u8; 32] {
        [8; 32]
    }

    fn interpretation(&self) -> Interpretation {
        Interpretation {
            law: 8,
            version: 1,
            method: Method::Custom { id: 6, version: 3 },
            integral: Integral::Custom(7),
            history: true,
            refinable: true,
        }
    }

    fn trial(&self, t: Trial<'_>) -> Result<(f64, f64), RandomError> {
        let past = t
            .history
            .iter()
            .rev()
            .find(|p| p.tick <= t.from.saturating_sub(1))
            .unwrap()
            .value;

        Ok((t.value + past * (t.to - t.from) as f64, 0.))
    }
}

#[test]
fn custom_memory_replays_across_checkpoint_and_incompatible_methods_fail() {
    let mut s = scene();
    let mut p = process(Dynamics::Custom { law: 8, version: 1 }, Delay.interpretation().method);

    p.initial = 1.;
    p.integral = Integral::Custom(7);
    p.max_step = 1;
    s.processes.push(p);

    let plan = compile_scenario(s).unwrap();

    assert_eq!(Run::new(&plan).err().unwrap().fault, Fault::Incompatible);

    let mut r = Run::with_laws(&plan, &[&Delay]).unwrap();

    let saved = r.checkpoint().unwrap();

    assert!(r.try_step(4, &mut (), |_| Err(Fault::Cancellation)).is_err());
    assert_eq!(saved, r.checkpoint().unwrap());

    r.advance(4, &mut ()).unwrap();
    assert_eq!(r.process(0), Some(8.));

    let mut r = Run::restore_with_laws(&plan, &r.checkpoint().unwrap(), &[&Delay]).unwrap();

    r.advance(6, &mut ()).unwrap();
    assert_eq!(r.process(0), Some(21.));
}

#[test]
fn adaptive_joint_solver_and_refinement() {
    let mut s = scene();
    let mut p = process(Dynamics::Affine { intercept: 0., slope: 0. }, Method::AdaptiveHeun);

    p.initial = 1.;
    p.links.push((1, -1.));

    let mut q = p.clone();

    q.initial = 0.;
    q.links[0] = (0, 1.);
    q.key = 200;
    s.processes = vec![p, q];

    let plan = compile_scenario(s).unwrap();
    let mut r = Run::new(&plan).unwrap();

    r.advance(256, &mut ()).unwrap();
    assert!(r.evidence().rejected_steps > 0 && r.evidence().max_local_error <= 1e-4);
    assert!((r.process(0).unwrap() - 1f64.cos()).abs() < 1e-4);
    assert!((r.process(1).unwrap() - 1f64.sin()).abs() < 1e-4);
}

#[test]
fn coupled_sweep_and_integral_conventions() {
    let mut s = scene();

    let mut p = process(
        Dynamics::Diffusion { drift: 0., volatility: 0.25, geometric: true },
        Method::EulerMaruyama,
    );

    p.driver = Some(0);
    p.initial = 1.;
    p.tolerance = 0.5;
    p.max_step = 64;
    p.integral = Integral::Stratonovich;
    s.drivers.push(driver(1, NORMAL));
    s.processes.push(p);
    assert_eq!(compile_scenario(s.clone()).unwrap_err().fault, Fault::Incompatible);
    s.processes[0].integral = Integral::Ito;

    let a = compile_scenario(s.clone()).unwrap();

    s.processes[0].max_step = 32;

    let fine = compile_scenario(s.clone()).unwrap();

    s.processes[0].method = Method::StochasticHeun;
    s.processes[0].integral = Integral::Stratonovich;

    let b = compile_scenario(s).unwrap();

    let evaluate = |r: &mut Run<'_>, end| {
        r.advance(end, &mut ())?;

        Ok(r.process(0).unwrap())
    };

    let result = compare(&a, Intervention::Paired(&b), &fine, 256, 128, &[], evaluate).unwrap();

    println!("{result:?}");
    assert!(result.refinement_rms > 0.0 && result.refinement_rms < 0.05);
    assert!((result.baseline.mean - 1.).abs() < 0.09);
    assert!((result.difference.mean - (0.03125f64.exp() - 1.)).abs() < 0.02);

    let independent = compare(
        &a,
        Intervention::Independent { plan: &b, group: 20 },
        &fine,
        256,
        128,
        &[],
        evaluate,
    )
    .unwrap();

    assert!(independent.difference.standard_error > result.difference.standard_error);
}

#[test]
fn renewal_preserves_overshoot_and_fails_before_ambiguous_time() {
    let mut s = scene();

    s.ticks_per_second = 1;
    s.routes = vec![route("Arrival", vec![])];

    let mut p = process(
        Dynamics::Hazard { intensity: 0.6, threshold: Some(1.) },
        Method::IntegratedHazard,
    );

    p.guard = Some(Guard { rearm: true, ..guard(0, 0.) });
    s.processes.push(p);

    let plan = compile_scenario(s.clone()).unwrap();
    let mut r = Run::new(&plan).unwrap();

    r.advance(2, &mut ()).unwrap();

    let mut r = Run::restore(&plan, &r.checkpoint().unwrap()).unwrap();

    r.advance(5, &mut ()).unwrap();
    assert_eq!(r.inbox(0, 0).unwrap().iter().map(|d| d.at.tick).collect::<Vec<_>>(), [2, 4, 5]);
    s.processes[0].dynamics = Dynamics::Hazard { intensity: 3., threshold: Some(1.) };

    let plan = compile_scenario(s).unwrap();
    let mut r = Run::new(&plan).unwrap();
    let before = r.checkpoint();

    assert_eq!(r.advance(1, &mut ()).unwrap_err().fault, Fault::Ordering);
    assert_eq!(before, r.checkpoint());
}

#[test]
fn interleaved_replicates_and_unrelated_queued_work_preserve_shocks() {
    let mut s = scene();

    s.drivers.push(driver(8, NORMAL));

    let send = |route| EffectIr::Send { route, delay: 1, fields: vec![] }.into();

    s.routes = vec![
        route("Signal", vec![send(1)]),
        route("ReadShock", vec![EffectIr::Record(ReadIr::Draw(0)).into()]),
        route("Extra", vec![send(3)]),
        route("Ignored", vec![]),
    ];

    s.events.push(event(20, 0, 0));

    let control = compile_scenario(s.clone()).unwrap();

    s.events.push(event(15, 2, 0));

    let extended = compile_scenario(s).unwrap();

    let observe = |p: &millrace::dynamics::DynamicPlan, replicate| {
        let mut r = Run::replicate(p, &[], Realisation { replicate, ..Default::default() }).unwrap();

        r.advance(1, &mut ()).unwrap();

        r.trace()
            .iter()
            .find_map(|e| {
                if let Outcome::Record(x) = e.outcome {
                    Some(x)
                } else {
                    None
                }
            })
            .unwrap()
    };

    let expected: Vec<_> = (0..32).map(|i| observe(&control, i)).collect();

    std::thread::scope(|scope| {
        for chunk in (0..32).collect::<Vec<_>>().chunks(8) {
            let expected = &expected;
            let extended = &extended;
            let ids = chunk.to_vec();

            scope.spawn(move || {
                for i in ids.into_iter().rev() {
                    assert_eq!(observe(extended, i), expected[i as usize]);
                }
            });
        }
    });
}

#[test]
fn observing_and_repacking_do_not_change_innovations() {
    let observe = |extra: bool| {
        let mut s = scene();
        let owner = u32::from(extra);

        if extra {
            s.actors.insert(0, "Unrelated".into())
        }

        let mut stream = driver(17, NORMAL);

        stream.owner = owner;
        s.drivers.push(stream);

        let mut a = route(
            "Origin",
            vec![EffectIr::Send { route: 1 - owner, delay: 1, fields: vec![] }.into()],
        );

        let mut b = route("Receiver", vec![EffectIr::Record(ReadIr::Draw(0)).into()]);

        for r in [&mut a, &mut b] {
            r.source = owner;
            r.recipient = owner;
        }

        if extra {
            a.actions.insert(0, EffectIr::Record(ReadIr::Literal(Value::Bool(true))).into());
            s.routes = vec![b, a];
        } else {
            s.routes = vec![a, b];
        }

        s.events.push(event(42, owner, 1));

        let p = compile_scenario(s).unwrap();
        let mut r = Run::new(&p).unwrap();

        r.advance(2, &mut ()).unwrap();

        (
            p.actor_ids[owner as usize],
            r.inbox(owner, 1 - owner).unwrap()[0].occurrence,
            r.trace().last().unwrap().outcome,
        )
    };

    assert_eq!(observe(false), observe(true));
}

#[test]
fn parallel_edges_need_distinct_keys() {
    let mut s = scene();
    let send = || EffectIr::Send { route: 1, delay: 1, fields: vec![] }.into();

    s.routes = vec![
        route("Origin", vec![send(), send()]),
        route("Target", vec![]),
    ];

    s.events.push(event(1, 0, 0));
    assert_eq!(compile_scenario(s.clone()).unwrap_err().fault, Fault::Duplicate);
    s.routes[0].actions[1].key = 7;

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();

    r.advance(2, &mut ()).unwrap();

    let events = r.inbox(0, 1).unwrap();

    assert_ne!(events[0].occurrence, events[1].occurrence);
}

#[test]
fn one_way_links_share_predictions_but_independent_rates_keep_their_step() {
    let mut s = scene();
    let mut fast = process(Dynamics::Affine { intercept: 1., slope: 0. }, Method::Linear);
    let mut slow = fast.clone();

    fast.max_step = 1;
    slow.key = 200;
    s.processes = vec![fast, slow];

    let plan = compile_scenario(s.clone()).unwrap();
    let mut r = Run::new(&plan).unwrap();

    r.advance(256, &mut ()).unwrap();
    assert_eq!(r.evidence().coordinate_trials, 257);
    assert_eq!(r.process(0), Some(1.));
    assert_eq!(r.process(1), Some(1.));

    s.processes[1].method = Method::AdaptiveHeun;
    s.processes[1].links.push((0, 1.));

    let plan = compile_scenario(s).unwrap();
    let mut r = Run::new(&plan).unwrap();

    r.advance(256, &mut ()).unwrap();
    assert_eq!(r.evidence().coordinate_trials, 512);
    assert_eq!(r.process(1), Some(1.5));
}

#[test]
fn grid_crossings_stop_independent_groups_and_survive_veto_and_restart() {
    use millrace::dynamics::Progress;

    let mut s = scene();

    s.routes = vec![route("Grid", vec![]), route("Exact", vec![])];

    let mut slow = process(Dynamics::Affine { intercept: 1., slope: 0. }, Method::Linear);

    slow.guard = Some(guard(1, 0.75));

    let mut grid = slow.clone();

    grid.key = 200;
    grid.method = Method::AdaptiveHeun;
    grid.guard = Some(guard(0, 0.5));
    s.processes = vec![slow, grid];

    let plan = compile_scenario(s).unwrap();
    let mut r = Run::new(&plan).unwrap();
    let saved = r.checkpoint().unwrap();

    assert!(
        r.try_step(256, &mut (), |progress| {
            assert_eq!(progress, Progress::Prefix(128));
            Err(Fault::Cancellation)
        })
        .is_err()
    );

    assert_eq!(saved, r.checkpoint().unwrap());
    assert_eq!(r.step(256, &mut ()).unwrap(), Progress::Prefix(128));
    assert_eq!(r.process(0), Some(0.5));
    assert_eq!(r.evidence().coordinate_trials, 129);

    let mut restored = Run::restore(&plan, &r.checkpoint().unwrap()).unwrap();

    r.advance(256, &mut ()).unwrap();
    restored.advance(256, &mut ()).unwrap();
    assert_eq!(r.inbox(0, 0).unwrap()[0].at.tick, 128);
    assert_eq!(r.inbox(0, 1).unwrap()[0].at.tick, 192);
    assert!(r.evidence().monitored_on_grid);
    assert_eq!(r.evidence().coordinate_trials, 259);
    assert_eq!(r.checkpoint().unwrap(), restored.checkpoint().unwrap());
}

#[test]
fn numerical_failure_rolls_back_an_already_advanced_component() {
    let mut s = scene();
    let p = process(Dynamics::Affine { intercept: 1., slope: 0. }, Method::Linear);
    let mut bad = process(Dynamics::Affine { intercept: 1., slope: 1. }, Method::AdaptiveHeun);

    bad.key = 200;
    bad.tolerance = 1e-12;
    s.processes = vec![p, bad];

    let plan = compile_scenario(s).unwrap();
    let mut run = Run::new(&plan).unwrap();
    let before = run.checkpoint().unwrap();

    assert_eq!(run.step(256, &mut ()).unwrap_err().fault, Fault::Numerical);
    assert_eq!(before, run.checkpoint().unwrap());
}

#[test]
fn adaptive_subdivision_yields_a_bounded_common_prefix() {
    use millrace::dynamics::Progress;

    let mut s = scene();
    let mut clock = process(Dynamics::Affine { intercept: 1., slope: 0. }, Method::Linear);

    clock.max_step = 2048;

    let mut integral = process(Dynamics::Affine { intercept: 0., slope: 0. }, Method::AdaptiveHeun);

    integral.key = 200;
    integral.links.push((0, 1.));
    integral.max_step = 2048;
    integral.tolerance = 1e-5;

    let mut independent = clock.clone();

    independent.key = 300;
    s.processes = vec![independent, integral, clock];

    let plan = compile_scenario(s).unwrap();
    let mut r = Run::new(&plan).unwrap();

    assert_eq!(r.step(2048, &mut ()).unwrap(), Progress::Prefix(1024));
    assert_eq!(r.process(0), Some(4.));
    assert_eq!(r.process(1), Some(8.));
    assert!(r.evidence().coordinate_trials > 4096);
    r.advance(2048, &mut ()).unwrap();
    assert_eq!(r.process(1), Some(32.));
}

#[test]
fn continuous_crossings_rejoin_recurring_deadlines_and_external_deliveries() {
    use millrace::dynamics::{Clock, ClockSource, FamiliesIr, compile_families};

    let mut scene = scene();

    scene.routes = vec![
        route("rise", vec![]),
        route("beat", vec![]),
        route("ingress", vec![]),
    ];

    let mut linear = process(Dynamics::Affine { intercept: 1., slope: 0. }, Method::Linear);

    linear.guard = Some(guard(0, 0.5));
    scene.processes.push(linear);
    scene.events.push(event(1, 2, 128));

    let mut family = FamiliesIr::default();

    family.clocks.push(Clock {
        route: 1,
        source: ClockSource::Periodic { first: 128, period: 128 },
        grouped: true,
        budget: 8,
        stop_before: Some(384),
    });

    let plan = compile_families(scene, family).unwrap();
    let mut run = Run::new(&plan).unwrap();

    run.advance(127, &mut ()).unwrap();

    let mut restored = Run::restore(&plan, &run.checkpoint().unwrap()).unwrap();

    for r in [&mut run, &mut restored] {
        r.advance(512, &mut ()).unwrap();

        for route in 0..3 {
            assert_eq!(r.inbox(0, route).unwrap()[0].at, Time::new(128, 0));
        }

        assert_eq!(r.inbox(0, 1).unwrap().len(), 2);
        assert_eq!(r.last_batch(), Some(Time::new(256, 0)));
    }

    assert_eq!(run.checkpoint().unwrap(), restored.checkpoint().unwrap());
}

#[test]
fn shared_schedule_and_restart_cost_do_not_scale_with_remaining_input_count() {
    fn plan(count: u64) -> millrace::dynamics::DynamicPlan {
        let mut s = scene();

        s.routes = vec![route("Tick", vec![])];
        s.events = (0..count).map(|id| event(id, 0, id / 4)).collect();

        compile_scenario(s).unwrap()
    }

    let empty = plan(0);
    let bytes = Run::new(&empty).unwrap().checkpoint().unwrap().len();

    for size in [4, 4096, 65536] {
        let plan = plan(size);
        let mut run = Run::new(&plan).unwrap();

        let cut = run.checkpoint_with_budget(bytes, bytes).unwrap();

        assert_eq!(cut.len(), bytes);
        assert_eq!(run.pending(), size as usize);

        let mut retry = Run::restore(&plan, &cut).unwrap();
        let rejected = retry.try_step(0, &mut (), |_| Err(Fault::Cancellation));

        assert_eq!(rejected.unwrap_err().fault, Fault::Cancellation);
        assert_eq!(retry.checkpoint().unwrap(), cut);

        run.advance(0, &mut ()).unwrap();
        retry.advance(0, &mut ()).unwrap();

        let image = run.checkpoint().unwrap();
        let restored = Run::restore(&plan, &image).unwrap();

        assert_eq!(restored.pending(), size as usize - 4);
        assert_eq!(restored.checkpoint().unwrap(), retry.checkpoint().unwrap());
        assert_eq!(restored.checkpoint().unwrap(), image);
    }
}

#[path = "processes/evolution.rs"]
mod evolution;
