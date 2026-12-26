use super::statistics::*;
use millrace::dynamics::{Address, Coupling, Driver, Law, Realisation, sample};

#[test]
fn quadrature_and_constrained_calibration_have_independent_controls() {
    let settings = Settings {
        lower: 0.,
        upper: 1.,
        tolerance: 1e-10,
        evaluations: 4097,
    };

    let integral = settings.integrate(f64::exp).unwrap();

    assert!((integral.value - (1f64.exp() - 1.)).abs() < 2e-10);

    assert_eq!(
        Settings { evaluations: 3, ..settings }.integrate(f64::exp),
        Err(Failure::Budget(3))
    );

    assert_eq!(settings.integrate(|_| f64::NAN), Err(Failure::NonFinite));

    let data: Vec<_> = (-10..=10)
        .map(|i| {
            let x = i as f64;

            (x, 1.5 + 0.625 * x)
        })
        .collect();

    let fit = calibrate(&data, [0., 1.]).unwrap();

    assert_eq!((fit.slope, fit.intercept, fit.slope_se), (0.625, 1.5, Some(0.)));

    let alt = settings
        .minimize(|a| data.iter().map(|&(x, y)| (y - 1.5 - a * x).powi(2)).sum())
        .unwrap();

    assert!((alt.parameter - fit.slope).abs() < 1e-9);
    assert_eq!(settings.minimize(|x| (x - 2.).powi(2)).unwrap().parameter, 1.);

    let clipped = calibrate(&data, [0., 0.4]).unwrap();

    assert!(clipped.constrained && clipped.slope_se.is_none());
    assert_eq!(calibrate(&[(1., 2.), (1., 3.)], [0., 1.]), Err(Failure::NonIdentifiable));
    assert_eq!(settings.minimize(|_| f64::INFINITY), Err(Failure::NonFinite));
}

#[test]
fn addressed_integration_replays_with_standard_error() {
    let d = Driver {
        owner: 0,
        key: 17,
        scope: 1,
        name: "U".into(),
        version: 1,
        law: Law::UniformOpen { lower: 0., upper: 1. },
        coupling: Coupling::Independent,
    };

    let estimate = || {
        monte_carlo(4096, |i| {
            let u = sample(
                &d,
                Realisation { seed: 23, replicate: i as u64, group: 0 },
                Address { occurrence: 1, purpose: 0 },
            )
            .unwrap();

            Ok(u * u)
        })
        .unwrap()
    };

    let m = estimate();

    assert_eq!(m, estimate());
    assert!((m.value - 1. / 3.).abs() < 5. * m.error_estimate);
    assert!((m.error_estimate - (4f64 / 45. / 4096.).sqrt()).abs() < 0.0004);
}
