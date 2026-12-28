use millrace_diagnostics::dynamics::Fault;
use millrace_experiments::pricing::{Coupling, Experiment};
use millrace_numerics::statistics::pricing::{Contract, Event, Law, Market, Side};
use millrace_symbols::dynamics::Realisation;

fn experiment() -> Experiment {
    Experiment {
        market: Market { spot: 100., rate: 0.03, yield_rate: 0.01 },
        contract: Contract { side: Side::Call, strike: 110., years: 1. },
        baseline: Law::Diffusion { sigma: 0.18 },
        alternative: Law::Jump {
            sigma: 0.18,
            event: Event { probability: 0.25, years: 0.2 },
            loss: 0.24,
        },
        coupling: Coupling::Common,
        key: 15,
        root: Realisation { seed: 314159, replicate: 23, group: 0 },
        samples: 8192,
    }
}

#[test]
fn exact_replay_and_common_draw_control() {
    let spec = experiment();
    let mut run = spec.prepare().unwrap();
    let mut continuous = run;

    run.advance(2048, &|| false).unwrap();

    let checkpoint = run;
    let pair = checkpoint.pair(2048).unwrap();

    assert!(matches!(run.finish(),Err(e) if e.fault==Fault::Unresolved));

    let count = std::cell::Cell::new(0);

    assert!(matches!(run.advance(spec.samples,&||{
        count.set(count.get()+1);
        count.get()>=20
    }),Err(e) if e.fault==Fault::Cancellation));

    assert_eq!(run.completed(), checkpoint.completed());
    assert_eq!(run.pair(2048).unwrap().alternative, pair.alternative);

    run.advance(spec.samples, &|| false).unwrap();
    continuous.advance(spec.samples, &|| false).unwrap();

    let report = run.finish().unwrap();
    let full = continuous.finish().unwrap();

    assert_eq!(report.difference.mean, full.difference.mean);
    assert_eq!(report.difference.standard_error, full.difference.standard_error);

    let [a, b] = report.analytic;

    for (obs, expected) in [
        (report.baseline, a),
        (report.alternative, b),
        (report.difference, b - a),
    ] {
        assert!((obs.mean - expected).abs() < 4. * obs.standard_error);
    }
}

#[test]
fn coupling_is_explicit_and_independent_groups_must_differ() {
    let mut spec = experiment();

    spec.samples = 256;
    spec.alternative = spec.baseline;

    let mut run = spec.prepare().unwrap();

    run.advance(spec.samples, &|| false).unwrap();

    let identical = run.finish().unwrap();

    assert_eq!(identical.difference.mean, 0.);
    assert_eq!(identical.difference.standard_error, 0.);

    spec.coupling = Coupling::Independent { group: spec.root.group };
    assert!(matches!(spec.prepare(),Err(e) if e.fault==Fault::Incompatible));

    spec.coupling = Coupling::Independent { group: 1 };

    let mut independent = spec.prepare().unwrap();

    independent.advance(spec.samples, &|| false).unwrap();

    let result = independent.finish().unwrap();

    assert_eq!(result.baseline.mean, identical.baseline.mean);
    assert!(result.difference.standard_error > 0.);
}
