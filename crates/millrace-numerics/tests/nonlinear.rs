use millrace_numerics::statistics::{
    Failure,
    nonlinear::{Active, Bounds, Settings},
};

fn settings() -> Settings<2> {
    Settings {
        bounds: [
            Bounds { lower: -5., upper: 5. },
            Bounds { lower: 0., upper: 4. },
        ],
        tolerance: 1e-8,
        evaluations: 100,
    }
}

#[test]
fn recover_nonlinear_parameters_from_different_starts() {
    for initial in [[0., 0.], [4.5, 3.8], [-1., 1.2]] {
        let fit = settings()
            .fit(initial, 40, |&[a, b], i| {
                let x = (i as f64) / 10.;
                let d = (-b * x).exp();

                Ok((a * d - 2.25 * (-0.7 * x).exp(), [d, -a * x * d]))
            })
            .unwrap();

        assert!((fit.parameters[0] - 2.25).abs() < 1e-7);
        assert!((fit.parameters[1] - 0.7).abs() < 1e-7);
        assert!(fit.sum_squares < 1e-14);
        assert!(fit.inverse_information.is_some());
    }
}

#[test]
fn independent_linear_control_and_boundary() {
    let solve = |slope: f64| {
        settings()
            .fit([0., 1.], 3, |&[a, b], i| {
                let x = i as f64;

                Ok((a + b * x - (2. + slope * x), [1., x]))
            })
            .unwrap()
    };

    let interior = solve(1.5);
    let inverse = interior.inverse_information.unwrap();

    for (a, e) in inverse.into_iter().flatten().zip([5. / 6., -0.5, -0.5, 0.5]) {
        assert!((a - e).abs() < 1e-12);
    }

    let boundary = solve(-0.2);

    assert_eq!(boundary.active, [Active::Interior, Active::Lower]);
    assert!((boundary.parameters[0] - 1.8).abs() < 1e-8);
    assert_eq!(boundary.parameters[1], 0.);
    assert!(boundary.inverse_information.is_none());
}

#[test]
fn failed_fit_never_exposes_parameters() {
    let mut s = settings();
    let err = s.fit([1., 1.], 4, |p, _| Ok((p[0] + p[1] - 2., [1., 1.]))).unwrap_err();

    assert_eq!(err.failure, Failure::NonIdentifiable);

    let err = s.fit([0., 0.], 3, |_, _| Ok((f64::NAN, [1., 1.]))).unwrap_err();

    assert_eq!(err.failure, Failure::NonFinite);

    let err = s.fit([0., 0.], 3, |_, _| Err(Failure::Cancelled)).unwrap_err();

    assert_eq!(err.failure, Failure::Cancelled);
    s.evaluations = 1;

    let err = s.fit([0., 0.], 3, |_, i| Ok((-1., [1., i as f64]))).unwrap_err();

    assert_eq!(err.failure, Failure::Budget(1));
    assert_eq!(err.evaluations, 1);
}

#[test]
fn nearly_dependent_columns_do_not_support_a_covariance_claim() {
    let s = settings();

    let err = s
        .fit([1., 1.], 4, |_, i| {
            Ok((
                0.,
                if i == 0 {
                    [1e-8, 1.]
                } else {
                    [0., 1e-8]
                },
            ))
        })
        .unwrap_err();

    assert_eq!(err.failure, Failure::NonIdentifiable);
}

#[test]
fn dynamic_qr_uses_the_authored_dimension() {
    use millrace_numerics::statistics::nonlinear::dynamic::Search;

    let n = 37;

    let search = Search {
        bounds: vec![Bounds { lower: -1., upper: 1. }; n],
        starts: vec![],
        tolerance: 1e-10,
        evaluations: 50,
    };

    let mut residual = |p: &[f64], i: usize, g: &mut [f64]| {
        g.fill(0.);
        g[i] = 1.;

        Ok(p[i] - (i as f64 / n as f64))
    };

    let fit = search.fit(&vec![0.; n], n, &mut residual).unwrap();

    assert!(fit.sum_squares < 1e-18);

    let inverse = fit.inverse_information.unwrap();

    for (i, row) in inverse.iter().enumerate() {
        for (j, &entry) in row.iter().enumerate() {
            assert_eq!(entry, f64::from(i == j));
        }
    }

    assert_eq!(
        search.fit(&[0.], n, &mut residual).unwrap_err().failure,
        Failure::InvalidSettings
    );
}
