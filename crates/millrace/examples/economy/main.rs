mod scenario;

use millrace::dynamics::{Kind, Run, compile_scenario};
use millrace::network::{Measure, Pair, Projection, Study, first_difference};
use scenario::{coarse, detailed, economy, stochastic};

fn main() {
    let compile = |budget, policy| compile_scenario(economy(budget, policy)).unwrap();
    let base = compile(400, detailed());
    let shock = compile(0, detailed());
    let mut a = Run::new(&base).unwrap();
    let mut b = Run::new(&shock).unwrap();

    for (name, run) in [("baseline", &mut a), ("liquidity shock", &mut b)] {
        run.advance(11, &mut ()).unwrap();

        let goods = run.stock_flow(0, &[0, 1, 2]).unwrap();
        let trade = &run.market().trades[0];
        let debt = run.exposure(0).unwrap().2;

        println!(
            "{name} | debt {debt} | bought {} at {} | consumed {} | remaining {} | cash {:?}",
            trade.quantity,
            trade.price,
            goods.consumed,
            goods.closing,
            run.balances()
        );
    }

    println!("First intervention difference {:?}", first_difference(&a, &b).unwrap());

    for (name, policy) in [
        ("two-level demand", coarse()),
        ("random demand", stochastic()),
    ] {
        let control = compile(400, policy.clone());
        let intervention = compile(0, policy);
        let map = &[Measure::SettledVolume(0)];

        let study = Study {
            baseline: Pair { detailed: &base, candidate: &control },
            intervention: Pair { detailed: &shock, candidate: &intervention },
            observable: Projection {
                unit: Kind::Shares(1),
                detailed: map,
                candidate: map,
            },
            horizon: 11,
            samples: 512,
            tolerance: 0.16,
            alpha: 0.05,
        };

        println!(
            "{name} | compatible {} | {:?}",
            study.baseline.compatible() && study.intervention.compatible(),
            study.evaluate(&[], |_| ()).unwrap()
        );
    }
}
