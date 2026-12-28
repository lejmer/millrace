use super::economy::{coarse, detailed, economy, stochastic};
use millrace::dynamics::{Dynamics, Fault, Integral, Kind, Method, Outcome, Process, Run, Value, compile_scenario};
use millrace::network::{Change, Measure, Pair, Projection, Response, StockFlow, Study, first_difference};

#[test]
fn shock_propagates_through_a_closed_stock_flow_control() {
    let base = compile_scenario(economy(400, detailed())).unwrap();
    let shock = compile_scenario(economy(0, detailed())).unwrap();
    let mut a = Run::new(&base).unwrap();
    let mut b = Run::new(&shock).unwrap();

    for (r, quantity, cash, debt) in [
        (&mut a, 6, [4, 600, 60, 6, 600, 0], 400),
        (&mut b, 2, [8, 200, 60, 2, 1000, 0], 0),
    ] {
        r.advance(7, &mut ()).unwrap();
        assert_eq!(r.exposure(0), Some((0, 4, debt)));
        assert_eq!(r.market().trades[0].quantity, quantity);
        assert_eq!(r.market().trades[0].price, 100);
        assert_eq!(r.stock_flow(0, &[0]).unwrap().imports, i128::from(quantity));
        assert_eq!(r.balances()[1], 0);
        assert!(r.market().trades[0].settled.is_none());
        r.advance(11, &mut ()).unwrap();
        assert_eq!(r.balances(), cash);
        assert_eq!(r.balances().iter().sum::<i64>(), 1270);

        let q = i128::from(quantity);

        assert_eq!(
            r.stock_flow(0, &[0, 1, 2]).unwrap(),
            StockFlow {
                opening: 0,
                produced: 6,
                imports: 2,
                exports: 1,
                consumed: q,
                closing: 7 - q,
            }
        );

        assert_eq!(
            r.stock_flow(0, &[0]).unwrap(),
            StockFlow { imports: q, exports: q, ..Default::default() }
        );

        assert_eq!(r.stock_flow(1, &[4, 5]).unwrap().consumed, 2);
        assert_eq!(r.stock_flow(0, &[0, 0]), Err(Fault::Duplicate));
        assert_eq!(r.stock_flow(0, &[4]), Err(Fault::Instrument));
        assert!(r.resources().valid(r.plan(), r.balances(), r.posted()));
    }

    let cause = first_difference(&a, &b).unwrap().unwrap();
    let record = cause.baseline.unwrap();

    assert_eq!(record.at.tick, 0);
    assert_eq!(record.outcome, Outcome::Record(Value::Money { unit: 0, minor: 400 }));
    assert_eq!(first_difference(&a, &a).unwrap(), None);
}

#[test]
fn migration_preserves_accepted_bids_loans_clocks_drivers_and_queued_work() {
    let build = |response| {
        let mut s = economy(400, response);

        s.processes.push(Process {
            key: 77,
            owner: 0,
            initial: 0.,
            dynamics: Dynamics::Affine { intercept: 2., slope: 0. },
            method: Method::Linear,
            integral: Integral::Pathwise,
            driver: None,
            tolerance: 1e-6,
            clock: None,
            max_step: 128,
            links: vec![],
            jumps: vec![],
            guard: None,
        });

        compile_scenario(s).unwrap()
    };

    let p = build(detailed());
    let q = build(stochastic());
    let mut r = Run::new(&p).unwrap();

    r.advance(6, &mut ()).unwrap();

    let saved = r.checkpoint().unwrap();
    let mut resumed = Run::restore_migrated(&p, &q, &saved).unwrap();
    let first = r.substitute(r.sequence(), &q).unwrap();

    assert_eq!(r.checkpoint().unwrap(), resumed.checkpoint().unwrap());
    assert_eq!(r.migrations(), [first]);
    assert_eq!(r.process(0), Some(12.));
    assert_eq!(r.exposure(0), Some((0, 4, 400)));
    assert_eq!(r.realisation(), p.realisation);

    for run in [&mut r, &mut resumed] {
        run.advance(7, &mut ()).unwrap();
        assert_eq!(run.market().unsettled(0).count(), 1);
        assert_eq!(run.market().trades[0].quantity, 6);

        run.edit(
            run.sequence(),
            &[
                Change::Disconnect(102),
                Change::Retire(5),
                Change::Retire(6),
            ],
        )
        .unwrap();

        run.substitute(run.sequence(), &p).unwrap();
    }

    let mut restored = Run::restore(&p, &r.checkpoint().unwrap()).unwrap();

    for run in [&mut r, &mut resumed, &mut restored] {
        run.advance(11, &mut ()).unwrap();
        assert_eq!(run.market().trades.len(), 1);
        assert_eq!(run.market().unsettled(0).count(), 0);
        assert_eq!(run.balances(), [4, 600, 60, 6, 600, 0]);
        assert_eq!(run.process(0), Some(22.));
        assert_eq!(run.migrations().len(), 2);
        assert!(!run.role_status(5).unwrap().0);
    }

    assert_eq!(r.checkpoint().unwrap(), restored.checkpoint().unwrap());

    // Switching before the publication must use the new policy and the
    // same addressed sample as a fresh run of that policy.
    let mut late = Run::new(&p).unwrap();

    late.advance(5, &mut ()).unwrap();
    late.substitute(late.sequence(), &q).unwrap();

    let mut direct = Run::new(&q).unwrap();

    for run in [&mut late, &mut direct] {
        run.advance(11, &mut ()).unwrap();
    }

    assert!(late.market().trades[0].quantity <= 2);
    assert_eq!(late.balances(), direct.balances());
}

#[test]
fn incompatible_migrations_fail_before_any_publication() {
    let p = compile_scenario(economy(400, detailed())).unwrap();
    let mut plans = vec![];

    for change in 0..6 {
        let mut s = economy(400, coarse());

        match change {
            0 => s.market.venues[0].settlement_delay += 1,
            1 => s.accounts[0].opening += 10,
            2 => s.network.as_mut().unwrap().definitions[4].output.as_mut().unwrap().delay += 1,
            3 => s.drivers[0].key += 1,
            4 => {
                s.network.as_mut().unwrap().bindings[4].as_mut().unwrap().argument =
                    millrace::dynamics::ReadIr::Balance(0)
            }
            _ => s.retention = millrace::dynamics::Retention::Required { archive: vec![], trace: false },
        }

        plans.push(compile_scenario(s).unwrap());
    }

    let mut r = Run::new(&p).unwrap();

    r.advance(7, &mut ()).unwrap();

    let saved = r.checkpoint().unwrap();

    for q in &plans {
        assert!(!(Pair { detailed: &p, candidate: q }).compatible());
        assert_eq!(r.substitute(r.sequence(), q), Err(Fault::Incompatible));
        assert_eq!(saved, r.checkpoint().unwrap());
    }

    let mut invalid = economy(400, stochastic());

    invalid.network.as_mut().unwrap().bindings[4].as_mut().unwrap().driver = None;
    assert_eq!(compile_scenario(invalid).unwrap_err().fault, Fault::Unresolved);

    assert_eq!(
        compile_scenario(economy(400, Response::Constant(Value::Int(1))))
            .unwrap_err()
            .fault,
        Fault::Type
    );
}

#[test]
fn identical_contracts_can_fail_the_distribution_and_intervention_tests() {
    let base = compile_scenario(economy(400, detailed())).unwrap();
    let shock = compile_scenario(economy(0, detailed())).unwrap();

    for (policy, expected) in [(coarse(), true), (stochastic(), false)] {
        let a = compile_scenario(economy(400, policy.clone())).unwrap();
        let b = compile_scenario(economy(0, policy)).unwrap();
        let map = &[Measure::SettledVolume(0)];

        let mut study = Study {
            baseline: Pair { detailed: &base, candidate: &a },
            intervention: Pair { detailed: &shock, candidate: &b },
            observable: Projection {
                unit: Kind::Shares(1),
                detailed: map,
                candidate: map,
            },
            horizon: 11,
            samples: 128,
            tolerance: 0.3,
            alpha: 0.05,
        };

        assert!(study.baseline.compatible() && study.intervention.compatible());

        let evidence = study.evaluate(&[], |_| ()).unwrap();

        assert_eq!(evidence.within_tolerance, expected);

        assert_eq!(
            evidence.paired_effect.empirical,
            if expected {
                0.
            } else {
                1.
            }
        );

        assert_eq!(study.evaluate(&[], |_| ()).unwrap(), evidence);
        study.observable.unit = Kind::Money(0);
        assert_eq!(study.evaluate(&[], |_| ()).unwrap_err().fault, Fault::Type);
    }
}

#[test]
fn threshold_index_matches_direct_sum_at_ties_and_wide_cancellation() {
    use millrace::network::Band;

    let bands = vec![
        Band { key: 5, minimum: 610, units: i64::MAX },
        Band { key: 6, minimum: 1, units: 2 },
        Band { key: 7, minimum: 610, units: 4 },
        Band { key: 8, minimum: 610, units: -i64::MAX },
    ];

    for budget in [0, 400] {
        let signal = 210 + budget;
        let expected: i128 = bands.iter().filter(|b| b.minimum <= signal).map(|b| i128::from(b.units)).sum();
        let p = compile_scenario(economy(budget, Response::Population(bands.clone()))).unwrap();
        let mut r = Run::new(&p).unwrap();

        r.advance(11, &mut ()).unwrap();
        assert_eq!(i128::from(r.market().trades[0].quantity), expected);
    }
}

#[test]
fn the_same_fill_index_can_refer_to_different_cash_obligations() {
    let a = compile_scenario(economy(400, detailed())).unwrap();
    let mut free = economy(400, detailed());

    free.market.venues[0].fee_per_lot = 0;

    let b = compile_scenario(free).unwrap();
    let mut base = Run::new(&a).unwrap();
    let mut variant = Run::new(&b).unwrap();

    base.advance(7, &mut ()).unwrap();
    variant.advance(7, &mut ()).unwrap();
    assert_eq!(base.market().events, variant.market().events);

    let diff = first_difference(&base, &variant).unwrap().unwrap();

    assert_eq!(diff.baseline.unwrap().at.tick, 7);
    assert_ne!(base.market().trades[0].fee, variant.market().trades[0].fee);

    let mut later = Run::new(&a).unwrap();

    later.advance(11, &mut ()).unwrap();
    assert_eq!(first_difference(&base, &later).unwrap().unwrap().index, base.trace().len());
}
