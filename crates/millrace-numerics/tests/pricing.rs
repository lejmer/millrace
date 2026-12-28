use millrace_numerics::statistics::{
    Failure, Settings,
    pricing::{Contract, Event, Law, Market, Side},
};

const MARKET: Market = Market { spot: 100., rate: 0.05, yield_rate: 0. };
const EVENT: Event = Event { years: 0.25, probability: 0.3 };
const CALL: Contract = Contract { side: Side::Call, strike: 100., years: 1. };

fn regime(base: f64, high: f64) -> Law {
    Law::Regime { event: EVENT, base, high }
}

fn jump(sigma: f64, loss: f64) -> Law {
    Law::Jump { event: EVENT, sigma, loss }
}

fn price(c: Contract, l: Law) -> f64 {
    MARKET.distribution(c, l).unwrap().analytic().unwrap().price
}

#[test]
fn benchmark_and_parity_under_cash_numeraire() {
    let flat = Law::Diffusion { sigma: 0.2 };

    assert!((price(CALL, flat) - 10.450583572185565).abs() < 2e-13);

    for law in [flat, regime(0.2, 0.55), jump(0.2, 0.25)] {
        for years in [0.1, 0.25, 0.5, 2.] {
            for strike in [65., 100., 125.] {
                let c = Contract { strike, years, ..CALL };
                let p = Contract { side: Side::Put, ..c };
                let forward = MARKET.spot - strike * (-MARKET.rate * years).exp();

                assert!((price(c, law) - price(p, law) - forward).abs() < 1e-12);

                if years < EVENT.years {
                    assert_eq!(price(c, law), price(c, flat));
                }
            }
        }
    }
}

#[test]
fn discounted_payoff_integration_is_independent_of_the_price_formula() {
    for law in [regime(0.16, 0.45), jump(0.19, 0.13)] {
        let d = MARKET.distribution(CALL, law).unwrap();

        let integrator = Settings {
            lower: -10.,
            upper: 10.,
            tolerance: 1e-8,
            evaluations: 1_048_577,
        };

        let estimate = integrator
            .integrate(|z| {
                let yes = d.payoff(0., z).unwrap();
                let no = d.payoff(0.9, z).unwrap();

                (EVENT.probability * yes + (1. - EVENT.probability) * no) * (-0.5 * z * z).exp()
                    / (2. * std::f64::consts::PI).sqrt()
            })
            .unwrap();

        assert!((estimate.value - d.analytic().unwrap().price).abs() < 2e-6);
    }
}

#[test]
fn sensitivities_match_independent_price_differences() {
    for law in [regime, jump] {
        let h = 1e-5;
        let c = Contract { strike: 110., side: Side::Put, ..CALL };
        let sensitivities = MARKET.distribution(c, law(0.2, 0.4)).unwrap().analytic().unwrap().sensitivities;
        let value = |x, y| price(c, law(x, y));
        let base = (value(0.2 + h, 0.4) - value(0.2 - h, 0.4)) / (2. * h);
        let other = (value(0.2, 0.4 + h) - value(0.2, 0.4 - h)) / (2. * h);

        assert!((base - sensitivities[0]).abs() < 1e-6);
        assert!((other - sensitivities[1]).abs() < 1e-6);
    }
}

#[test]
fn reject_invalid_laws_and_draws() {
    for law in [jump(0.2, 1.), regime(0.2, 0.1), jump(f64::NAN, 0.2)] {
        assert!(matches!(MARKET.distribution(CALL, law), Err(Failure::InvalidSettings)));
    }

    let law = MARKET.distribution(CALL, regime(0.2, 0.5)).unwrap();

    assert!(law.payoff(1., 0.).is_err());
    assert!(law.payoff(0., f64::INFINITY).is_err());
}

#[test]
fn stochastic_discounting_preserves_the_curve_and_prices_both_legs() {
    use millrace_numerics::statistics::pricing::DiscountRisk;

    let contract = Contract { years: 2., ..CALL };
    let risk = DiscountRisk::ho_lee(contract.years, 0.06).unwrap();
    let mut discount = 0.;
    let mut value = 0.;

    // Integrate over the independent rate innovation, using fixed-rate
    // calls with the corresponding present value of the strike.
    for i in -900..=900 {
        let z = f64::from(i) / 100.;
        let weight = (-0.5 * z * z).exp() / (2. * std::f64::consts::PI).sqrt() / 100.;
        let factor = risk.factor(z).unwrap();
        let scenario = Contract { strike: contract.strike * factor, ..contract };

        discount += weight * factor;
        value += weight * price(scenario, regime(0.18, 0.52));
    }

    let analytic = |side| {
        let distribution = MARKET.distribution(Contract { side, ..contract }, regime(0.18, 0.52)).unwrap();

        risk.analytic(distribution).unwrap().price
    };

    let call = analytic(Side::Call);
    let put = analytic(Side::Put);

    assert!((discount - 1.).abs() < 1e-13);
    assert!((call - value).abs() < 1e-11);
    assert!((call - put - MARKET.spot + contract.strike * (-0.1_f64).exp()).abs() < 1e-11);
    assert!(DiscountRisk::ho_lee(0., 0.1).is_err());
    assert!(DiscountRisk::ho_lee(1., -0.1).is_err());
    assert!(risk.factor(f64::NAN).is_err());
}
