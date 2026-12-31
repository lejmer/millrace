//! Run two operational Lévy components and pass only committed prices
//! to the written Renko transition, without retaining a history of paths.
use millrace::{
    Data,
    dynamics::{
        Coupling, Direction, Driver, DynamicPlan, Dynamics, EffectIr, Guard, Integral, JumpBin, Law, Method, Process,
        Quantization, ReadIr, RouteIr, Run, ScenarioIr, TimeChange, Value, compile_scenario,
    },
};
use millrace_frontend::Workspace;
use millrace_numerics::Number;
use millrace_source::{SourceRevision, SourceSnapshot};
use millrace_vm::procedure::{Limits, Machine};

const TERMS: &str = include_str!("../../../examples/empirical/activity.mr");
const RENKO: &str = include_str!("../../../examples/empirical/renko.mr");
const FREQUENCY: u32 = 16;

fn workspace() -> Workspace {
    let mut w = Workspace::standard();

    for (file, path, text) in [(100, "activity.mr", TERMS), (101, "renko.mr", RENKO)] {
        let source = SourceSnapshot::new(SourceRevision { file, revision: 0 }, path, text).unwrap();

        w = w.update(source).unwrap();
    }

    w
}

fn real(value: &Data) -> f64 {
    let Data::Num(Number::Real(x)) = value else {
        panic!("expected a real coefficient")
    };

    *x
}

fn driver(key: u64, law: Law) -> Driver {
    Driver {
        scope: 0,
        name: format!("innovation{key}"),
        owner: 0,
        key,
        version: 1,
        law,
        coupling: Coupling::Independent,
    }
}

fn process(key: u64, dynamics: Dynamics, driver: Option<usize>) -> Process {
    Process {
        key,
        owner: 0,
        initial: 0.,
        dynamics,
        method: if driver.is_some() {
            Method::Increments
        } else {
            Method::Linear
        },
        integral: Integral::Pathwise,
        driver,
        tolerance: 1e-8,
        max_step: FREQUENCY.into(),
        jumps: vec![],
        links: vec![],
        clock: None,
        guard: None,
    }
}

fn component(value: &Data, slot: usize, source: usize) -> Process {
    let Data::Record(fields) = value else {
        panic!("expected a component")
    };

    let [drift, volatility, intensity, size] = fields.as_ref() else {
        panic!("component layout")
    };

    let law = Dynamics::Levy {
        drift: real(drift),
        volatility: real(volatility),
        cutoff: 0.,
        small_variance: 0.,
        gaussian_tail: false,
    };

    let mut p = process(slot as u64, law, Some(slot));

    p.jumps.push(JumpBin {
        key: 1,
        intensity: real(intensity),
        size: real(size),
    });

    p.clock = Some(TimeChange {
        process: source,
        ticks_per_unit: 4096,
        quantization: Quantization::Floor,
    });

    p
}

fn market(w: &Workspace) -> DynamicPlan {
    let Data::Record(terms) = w.evaluate("empirical.activity", "parameters").unwrap() else {
        panic!("expected parameters")
    };

    let [positive, negative, initial, feedback, shape, scale] = terms.as_ref() else {
        panic!("two sided layout")
    };

    let activity = real(shape);
    let scale = real(scale);

    let plus = process(2, Dynamics::Affine { intercept: real(initial), slope: 0. }, None);
    let mut minus = process(3, Dynamics::Gamma { activity, scale }, Some(2));

    // The first large burst of downside activity changes the future
    // upside rate at the next committed event, never retrospectively.
    minus.guard = Some(Guard {
        level: 0.75,
        direction: Direction::Rising,
        inclusive: true,
        initially_active: false,
        rearm: false,
        route: 0,
        batch: 0,
    });

    let feedback = RouteIr {
        name: "Activity".into(),
        source: 0,
        recipient: 0,
        event: "Burst".into(),
        fields: vec![],
        validity: None,
        ordered: false,
        call: None,
        actions: vec![
            EffectIr::Rate {
                process: 2,
                value: ReadIr::Literal(Value::Real(real(feedback))),
            }
            .into(),
        ],
    };

    compile_scenario(ScenarioIr {
        actors: vec!["Exchange".into()],
        ticks_per_second: FREQUENCY,
        batch_limit: 16,
        work_limit: 10000,
        processes: vec![
            component(positive, 0, 2),
            component(negative, 1, 3),
            plus,
            minus,
        ],
        drivers: vec![
            driver(11, Law::Levy),
            driver(12, Law::Levy),
            driver(13, Law::Gamma { activity, scale }),
        ],
        routes: vec![feedback],
        ..Default::default()
    })
    .unwrap()
}

fn ratio(value: i64) -> Data {
    Data::Num(Number::Ratio(value.into()))
}

fn simulate(restart: bool, mut emit: impl FnMut(u64, i64, i64)) {
    let w = workspace();
    let plan = market(&w);
    let mut run = Run::new(&plan).unwrap();
    let checked = w.procedures("empirical.renko", &|| false).unwrap().unwrap();
    let code = &checked.as_ref().as_ref().unwrap().plan;
    let find = |name: &str| code.routines.iter().position(|r| r.name.as_ref() == name).unwrap();
    let observe = find("empirical.renko.observe_print");
    let mut vm = Machine::prepare(code, Limits::default()).unwrap();

    // Price storage is in öre. Round explicitly at the observation
    // boundary. The log-price process never reads the rounded value.
    let mut reference = ratio(10000);
    let mut emissions = 0;

    for tick in 1..=128 {
        run.advance(tick, &mut ()).unwrap();

        let log_return = run.process(0).unwrap() - run.process(1).unwrap();
        let price = (10000. * log_return.exp()).round_ties_even();

        assert!((1.0..=9_007_199_254_740_992.).contains(&price));

        let time = Data::Num(Number::Ratio(
            millrace_numerics::Rational::new(tick as i64, FREQUENCY.into()).unwrap(),
        ));

        let inputs = [
            reference,
            ratio(price as i64),
            ratio(200),
            time,
            Data::Num(Number::Int(tick as i64)),
        ];

        let Data::Record(result) = vm.evaluate(observe, &inputs).unwrap() else {
            panic!("expected summary")
        };

        let [
            Data::Num(Number::Ratio(close)),
            Data::Num(Number::Int(count)),
        ] = result.as_ref()
        else {
            panic!("summary layout")
        };

        reference = Data::Num(Number::Ratio(*close));

        if *count > 0 {
            emit(tick, *count, close.numerator());
            emissions += count;
        }

        if restart && tick == 64 {
            let checkpoint = (run.checkpoint().unwrap(), reference);

            run = Run::restore(&plan, &checkpoint.0).unwrap();
            reference = checkpoint.1;
            vm = Machine::prepare(code, Limits::default()).unwrap();
        }
    }

    assert_eq!(run.inbox(0, 0).unwrap().len(), 1);
    assert!(emissions > 0);
}

fn main() {
    simulate(true, |tick, count, close| {
        println!("tick {tick:3}   bricks {count:2}   close {close} öre")
    });
}

#[test]
fn restored_observations_preserve_every_crossing() {
    let collect = |restart| {
        let mut rows = Vec::new();

        simulate(restart, |tick, count, close| rows.push((tick, count, close)));

        rows
    };

    let rows = collect(false);

    assert_eq!(rows, collect(true));
    assert!(rows.iter().any(|&(t, n, _)| t > 64 && n > 1));

    let mut previous = 10000;

    for (_, count, close) in rows {
        assert_eq!((close - previous).abs(), count * 200);
        previous = close;
    }
}

#[test]
fn operational_displacements_cannot_cross_nominal_clocks() {
    let code = r#"
        module clocks;

        using std.evolution;

        unit Up: Clock;
        unit Down: Clock;

        func shifted(pos t: ActivityInstant<Up>, pos d: Elapsed<Up>) -> ActivityInstant<Up>
            = elapse(t, amount = d);
    "#;

    for (text, expected) in [
        (code.to_string(), false),
        (code.replace("Elapsed<Up>", "Elapsed<Down>"), true),
    ] {
        let source = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "clocks.mr", text).unwrap();
        let w = Workspace::standard().update(source).unwrap();
        let diagnostics = w.diagnostics(1, &|| false).unwrap();

        assert_eq!(diagnostics.has_errors(), expected, "{diagnostics:?}");
    }
}
