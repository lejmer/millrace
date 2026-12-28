use millrace_numerics::statistics::log_returns;
use millrace_stochastic::{Address, Stream};
use millrace_symbols::dynamics::{Coupling, Driver, Law, Realisation};

#[test]
fn irregular_history_recovers_historical_parameters_with_nominal_coverage() {
    let driver = Driver {
        scope: 0,
        name: "history".into(),
        owner: 0,
        key: 1,
        version: 1,
        law: Law::Normal { mean: 0.0, deviation: 1.0 },
        coupling: Coupling::Independent,
    };

    let mut coverage = [0u32; 2];
    let mut bias = [0.0; 2];
    let drift = 0.0001;
    let vol = 0.003;

    for replicate in 0..256 {
        let stream = Stream::new(&driver, Realisation { seed: 2612, replicate, group: 0 });
        let mut history = vec![(0, 1_000_000_000)];
        let mut time = 0;
        let mut x = 0.0;

        for occurrence in 0..256 {
            let ticks = 1 + occurrence % 7;
            let dt = ticks as f64;
            let z = stream.normal(Address { purpose: 0, occurrence });

            x += drift * dt + vol * dt.sqrt() * z;
            time += ticks;
            history.push((time, (1e9 * x.exp()).round() as i64));
        }

        let fit = log_returns::fit(&history, 1.into()).unwrap();

        for (i, diff) in [fit.drift - drift, fit.volatility - vol].into_iter().enumerate() {
            let z = diff / fit.variance[i].sqrt();

            bias[i] += z;
            coverage[i] += u32::from(z.abs() <= 1.96);
        }
    }

    for i in 0..2 {
        assert!((225..=255).contains(&coverage[i]), "coverage {coverage:?}");
        assert!((bias[i] / 256.).abs() < 0.3, "standardised bias {bias:?}");
    }
}
