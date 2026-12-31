use millrace_experiments::estimators::{Design, Observation, Rule, calibration::Budget, surface};
use millrace_numerics::statistics::Failure;
use millrace_stochastic::Address;
use millrace_symbols::dynamics::Realisation;

const DESIGN: Design = Design {
    root: Realisation { seed: 55, replicate: 0, group: 1 },
    key: 72,
};

#[test]
fn units_and_controls() {
    let run = |rule| {
        DESIGN
            .estimate(64, rule, 0., &mut [0.; 2], |u| Ok(Observation::plain(u[0] + u[1])))
            .unwrap()
    };

    let pair = run(Rule::Antithetic);

    assert_eq!(pair.evaluations, 128);
    assert_eq!(pair.independent_units, 64);
    assert_eq!(pair.estimate.mean, 1.);
    assert!(pair.estimate.standard_error < 1e-15);

    let grid = run(Rule::Lattice { points: 64, generators: &[1, 19] });

    assert_eq!(grid.evaluations, 4096);
    assert!((grid.estimate.mean - 1.).abs() < 0.016);
    assert!(grid.estimate.standard_error < run(Rule::Independent).estimate.standard_error);

    assert_eq!(
        grid.estimate.mean,
        run(Rule::Lattice { points: 64, generators: &[1, 19] }).estimate.mean
    );

    let exact = DESIGN
        .estimate(32, Rule::Stratified(16), 1., &mut [0.], |u| {
            Ok(Observation {
                response: u[0],
                centered_control: u[0] - 0.5,
                density_ratio: 1.,
            })
        })
        .unwrap();

    assert_eq!(exact.estimate.mean, 0.5);

    let weighted = DESIGN
        .estimate(64, Rule::Antithetic, 0., &mut [0.], |u| {
            Ok(Observation {
                response: 1.,
                density_ratio: 2. * u[0],
                centered_control: 0.,
            })
        })
        .unwrap();

    assert_eq!(weighted.estimate.mean, 1.);

    let estimate = DESIGN
        .multilevel(&[16, 8, 4], |level, _, _| {
            Ok((level as f64 + 1., (level > 0).then_some(level as f64)))
        })
        .unwrap();

    assert_eq!(estimate.mean, 3.);
    assert_eq!(estimate.standard_error, 0.);
}

#[test]
fn grow_only_unresolved_prefix_and_verify_separately() {
    let budget = Budget {
        first: 8,
        maximum: 33,
        verification: 64,
        width: 1.,
        errors: 2.,
    };

    let mut calls = 0;

    let tie = budget
        .fit(DESIGN, 2, 1, |_, _, _, out| {
            calls += 1;
            out[0] = 0.;

            Ok(())
        })
        .unwrap();

    assert!(!tie.resolved);
    assert_eq!(calls, 4 * (33 + 64));
    assert_eq!(calls, tie.evaluations);
    assert!(matches!(budget.fit(DESIGN, 2, 1, |_, _, _, _| Ok(())), Err(Failure::NonFinite)));

    let mut first = vec![];

    let result = budget
        .fit(DESIGN, 3, 1, |k, stream, i, out| {
            let z = stream.open(Address { occurrence: i, purpose: 0 }) - 0.5;

            if i == 0 {
                first.push(z)
            }

            out[0] = z + 2. * (k as f64 - 1.);

            Ok(())
        })
        .unwrap();

    assert_eq!(first[0], first[1]);
    assert_ne!(first[0], first[3]);
    assert!(result.resolved);
    assert_eq!(result.winner, 1);
    assert_eq!(result.units, 8);
}

#[test]
fn one_advance_per_interval_and_path() {
    let mut states = [0.; 10];
    let strikes = [1., 2., 2., 4., 14., 100.];
    let mut work = 0;

    surface::simulate(
        &mut states,
        &[1., 2., 4.],
        |i, _, a, b, x| {
            *x += (i + 1) as f64 * (b - a);
            work += 1;

            Ok(())
        },
        |_, states| {
            let mut pairs = states
                .iter()
                .enumerate()
                .map(|(i, &s)| (s, 1. / (1. + i as f64)))
                .collect::<Vec<_>>();

            let mut out = [0.; 6];

            surface::calls(&mut pairs, &strikes, &mut out)?;

            for (&strike, &value) in strikes.iter().zip(&out) {
                let direct = pairs.iter().map(|(x, d)| (x - strike).max(0.) * d).sum::<f64>() / 10.;

                assert!((value - direct).abs() < 1e-13)
            }

            Ok(())
        },
    )
    .unwrap();

    assert_eq!(work, 30);
}

#[test]
fn candidate_count_comes_from_the_design() {
    let budget = Budget {
        first: 2,
        maximum: 2,
        verification: 2,
        width: 1.,
        errors: 2.,
    };

    let result = budget
        .fit(DESIGN, 513, 1, |k, _, _, out| {
            out[0] = k as f64;

            Ok(())
        })
        .unwrap();

    assert_eq!(result.evaluations, 2 * 4 * 513);
    assert!(result.resolved);
}
