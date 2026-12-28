use millrace_numerics::statistics::{
    Failure, Settings,
    computation::{Method, Representation, Target},
    fourier::Grid,
    parabolic::{Generator, Mesh},
};
use std::f64::consts::PI;

#[test]
fn no_implicit_method_or_measure_switch() {
    let target = Target {
        revision: [1; 32],
        measure: [2; 32],
        numeraire: [3; 32],
    };

    let alternatives = [Representation {
        target,
        method: Method::Analytic,
        premises: Box::new([[9; 32]]),
        implementation: |x: f64| x.exp(),
    }];

    let select = |t: Target, allowed: &[Method], ok| t.select(allowed, &alternatives, |_| ok);
    let allowed = &[Method::Analytic];

    assert!(select(target, allowed, false).is_err());
    assert!(select(Target { measure: [7; 32], ..target }, allowed, true).is_err());
    assert!(select(target, &[Method::MonteCarlo], true).is_err());
    assert_eq!((select(target, allowed, true).unwrap().implementation)(0.), 1.);
}

#[test]
fn bracket_work_and_failures() {
    let s = Settings {
        lower: 0.,
        upper: 2.,
        evaluations: 64,
        tolerance: 1e-10,
    };

    let root = s.root(|x| Ok(x * x - 2.)).unwrap();

    assert!((root.value - 2f64.sqrt()).abs() <= root.error_estimate);
    assert_eq!(s.root(Ok).unwrap().evaluations, 1);
    assert_eq!(s.root(|x| Ok(x + 1.)), Err(Failure::InvalidSettings));
    assert_eq!(Settings { evaluations: 2, ..s }.root(|x| Ok(x - 1.)), Err(Failure::Budget(2)));
    assert_eq!(s.try_integrate(|_| Err(Failure::Cancelled)), Err(Failure::Cancelled));
}

#[test]
fn invert_shifted_gaussian() {
    for (n, du) in [(256, 0.1), (512, 0.1), (512, 0.05)] {
        let mut out = vec![0.; n];
        let grid = Grid { start: -5., frequency_step: du };

        let dx = grid
            .invert(&mut vec![(0., 0.); n], &mut out, |u| {
                let (s, c) = (1.2 * u).sin_cos();

                let scale = (-0.5 * u * u).exp();

                Ok((c * scale, s * scale))
            })
            .unwrap();

        for (i, &value) in out.iter().enumerate() {
            let x = grid.start + dx * i as f64;

            if x > 5. {
                break;
            }

            let expected = (-0.5 * (x - 1.2).powi(2)).exp() / (2. * PI).sqrt();

            assert!((value - expected).abs() < 2e-14)
        }
    }
}

#[test]
fn heat_mode_converges_and_rejects_negative_diffusion() {
    let error = |n: usize, steps, variance| {
        let dx = 1. / n as f64;
        let mut v = (0..=n).map(|i| (i as f64 * dx * PI).sin()).collect::<Vec<_>>();
        let mesh = Mesh { start: 0., spacing: dx, horizon: 0.1, steps };

        mesh.evolve(
            &mut v,
            &mut vec![0.; n + 1],
            |_| Ok((0., 0.)),
            |_, _| Ok(Generator { drift: 0., variance, killing: 0., source: 0. }),
        )?;

        Ok((v[n / 2] - (-PI * PI * 0.1).exp()).abs())
    };

    let coarse = error(32, 64, 2.).unwrap();
    let fine = error(64, 256, 2.).unwrap();

    assert!(fine < 0.001 && fine < 0.27 * coarse);
    assert_eq!(error(8, 8, -1.), Err(Failure::InvalidSettings));
}

#[test]
fn cached_geometry_matches_uncached_including_large_blocks() {
    let grid = Grid { start: -0.75, frequency_step: 0.125 };

    for n in [128, 8192] {
        assert!(matches!(grid.prepare(n, 24 * n - 1), Err(Failure::Budget(0))));

        let plan = grid.prepare(n, 24 * n).unwrap();
        let mut scratch = vec![(0., 0.); n];
        let mut expected = vec![0.; n];
        let mut got = vec![0.; n];

        let sample = |u: f64| Ok((1. / (1. + u * u), u / (1. + u * u)));

        assert_eq!(grid.invert(&mut scratch, &mut expected, sample), Ok(plan.step()));

        assert_eq!(
            plan.invert(&mut scratch, &mut got, |_, _| Err(Failure::Cancelled)),
            Err(Failure::Cancelled)
        );

        plan.invert(&mut scratch, &mut got, |_, u| sample(u)).unwrap();
        assert_eq!(got, expected);
    }
}
