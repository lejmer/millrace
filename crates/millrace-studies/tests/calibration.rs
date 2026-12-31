use millrace_core::ColumnId;
use millrace_data::{Column, Fact, Key, Snapshot, Source, Time, Values};
use millrace_model_ir::data::Purpose;
use millrace_numerics::statistics::{
    Failure,
    nonlinear::{Bounds, Settings},
};
use millrace_studies::{
    calibration::*,
    estimation::{Error, Sample},
};
use millrace_symbols::{Domain, Type};

const MARKET: Market = Market { spot: 100., rate: 0.03, yield_rate: 0.01 };
const EVENT: Event = Event { years: 0.2, probability: 0.25 };

// Independent scalar Python math.erfc calculation, multiplied by 10^6
// and rounded once. Half-year and one-year calls in ascending strike.
const REGIME: [i64; 10] = [
    21603153, 13347772, 7188110, 3561549, 1804295, 23821307, 16502341, 10861103, 6995296, 4579276,
];
const JUMP: [i64; 10] = [
    22142712, 14498517, 8173448, 3779773, 1411658, 23244163, 15956353, 10101253, 5852286, 3105488,
];
const FLAT: [i64; 10] = [
    20840544, 12026388, 5534357, 1983044, 559026, 22011804, 14065355, 8053074, 4139960, 1929942,
];

fn chain(prices: &[i64], purpose: Purpose, cutoff: u64) -> Result<Surface, Error> {
    let mut keys = (0..prices.len()).collect::<Vec<_>>();

    keys.push(prices.len() - 1);

    let facts = keys
        .iter()
        .enumerate()
        .map(|(i, &sequence)| Fact {
            key: Key { entity: 1, event: 0, sequence: sequence as u64 },
            revision: u64::from(i == prices.len()),
            available: Time::new(
                if i == prices.len() {
                    5
                } else {
                    0
                },
                0,
            ),
        })
        .collect();

    let decimal = |id, v| Column {
        id: ColumnId(id),
        ty: Type::number(Domain::Rational),
        values: Values::Decimal { coefficients: v, scale: 6 },
        nulls: None,
    };

    let mut asks = keys.iter().map(|&i| prices[i] + 50000).collect::<Vec<_>>();

    *asks.last_mut().unwrap() = 1;

    let data = Snapshot::prepare(
        Source(4),
        [0; 32],
        facts,
        vec![
            decimal(0, keys.iter().map(|i| (80 + 10 * (i % 5) as i64) * 1_000_000).collect()),
            decimal(1, keys.iter().map(|&i| prices[i] - 50000).collect()),
            decimal(2, asks),
            Column {
                id: ColumnId(3),
                ty: Type::Bool,
                values: Values::Boolean(vec![true; keys.len()]),
                nulls: None,
            },
            Column {
                id: ColumnId(4),
                ty: Type::number(Domain::Int),
                values: Values::Integer(
                    keys.iter()
                        .map(|&i| {
                            if i < 5 {
                                15768000
                            } else {
                                31536000
                            }
                        })
                        .collect(),
                ),
                nulls: None,
            },
        ],
        &|| false,
    )?;

    let sample = Sample {
        entity: 1,
        window: 0..1,
        known_at: Time::new(cutoff, 0),
        purpose,
        policy: [1; 32],
        tick_seconds: 1.into(),
    };

    let c = Columns {
        strike: ColumnId(0),
        bid: ColumnId(1),
        ask: ColumnId(2),
        call: ColumnId(3),
        expiry: ColumnId(4),
    };

    Surface::prepare(&data, &|_, f: Fact| Some(f.available), sample, c, MARKET, 100, &|| false)
}

const VOL: Bounds = Bounds { lower: 0.05, upper: 0.32 };
const BASE: Settings<1> = Settings { bounds: [VOL], tolerance: 1e-6, evaluations: 64 };

#[test]
fn recover_both_alternatives_and_compare_the_constant_control() {
    let control = chain(&FLAT, Purpose::Training, 0)
        .unwrap()
        .diffusion(0.25, BASE, &|| false)
        .unwrap();

    assert!((control.fit.parameters[0] - 0.18).abs() < 1e-7);

    for (prices, family, target, second) in [
        (REGIME, Alternative::Regime(EVENT), 0.52, Bounds { lower: 0.33, upper: 0.75 }),
        (JUMP, Alternative::Jump(EVENT), 0.24, Bounds { lower: 0.01, upper: 0.55 }),
    ] {
        let training = chain(&prices, Purpose::Training, 0).unwrap();

        let settings = Settings {
            bounds: [VOL, second],
            tolerance: 1e-6,
            evaluations: 100,
        };

        let baseline = training.diffusion(0.25, BASE, &|| false).unwrap();

        for start in [[0.10, second.lower], [0.30, second.upper]] {
            let result = training.alternative(family, start, settings, &|| false).unwrap();

            assert!((result.fit.parameters[0] - 0.18).abs() < 1e-6);
            assert!((result.fit.parameters[1] - target).abs() < 1e-6);
            assert!(result.fit.sum_squares < 1e-8);
            assert!(baseline.fit.sum_squares > 100.);
            assert!(result.residuals.iter().all(|r| r.inside && r.quote.fact.revision == 0));
        }
    }
}

#[test]
fn refuse_a_crossed_correction_and_protect_held_out_quotes() {
    assert!(matches!(chain(&REGIME, Purpose::Training, 5), Err(Error::Invalid(_))));

    let validation = chain(&REGIME, Purpose::Holdout, 0).unwrap();

    assert!(matches!(validation.diffusion(0.18, BASE, &|| false), Err(Rejection::Protected)));
    assert_eq!(validation.score(Law::Diffusion { sigma: 0.18 }, &|| false).unwrap().len(), 10);

    let training = chain(&REGIME, Purpose::Training, 0).unwrap();
    let err = training.diffusion(0.25, BASE, &|| true).unwrap_err();

    assert!(matches!(err,Rejection::Solver(e) if e.failure==Failure::Cancelled));
}

#[test]
fn same_in_sample_price_does_not_identify_a_surface() {
    let training = chain(&REGIME[..1], Purpose::Training, 0).unwrap();
    let fit = training.diffusion(0.15, BASE, &|| false).unwrap();
    let alternative = Law::Regime { event: EVENT, base: 0.18, high: 0.52 };

    assert!(training.score(alternative, &|| false).unwrap()[0].error.abs() < 1e-6);
    assert!(fit.residuals[0].error.abs() < 1e-6);

    let test = Contract { side: Side::Call, strike: 110., years: 1. };
    let value = |law| MARKET.distribution(test, law).unwrap().analytic().unwrap().price;

    assert!((value(fit.law) - value(alternative)).abs() > 0.25);
}

#[test]
fn held_out_strikes_cannot_change_training_or_select_a_start() {
    let study = |prices: &[i64]| {
        chain(prices, Purpose::Training, 0)
            .unwrap()
            .compare(&[8, 1], Design::european(EVENT), &|| false)
            .unwrap()
    };

    let control = study(&REGIME);
    let mut changed = REGIME;

    changed[1] += 1_000_000;
    changed[8] -= 1_000_000;

    let altered = study(&changed);

    fn compare<const N: usize>(a: &Evaluation<N>, b: &Evaluation<N>) {
        let fit = a.best.as_ref().unwrap();

        assert_eq!(fit.fit.parameters, b.best.as_ref().unwrap().fit.parameters);
        assert_eq!(fit.residuals.len(), 8);
        assert_eq!(fit.identity.withheld.as_ref(), &[1, 8]);
        assert_eq!(a.trials.len(), 3);
        assert_eq!(a.validation.len(), 2);

        for (x, y) in a.validation.iter().zip(&b.validation) {
            assert_eq!(x.price, y.price);
            assert_eq!(x.local_scale, y.local_scale);
            assert!((x.error - y.error).abs() > 0.99);
        }
    }

    compare(&control.control, &altered.control);
    compare(&control.regime, &altered.regime);
    compare(&control.jump, &altered.jump);
    assert!(control.regime.validation.iter().all(|res| res.inside));
    assert!(altered.regime.validation.iter().all(|res| !res.inside));
    assert!(control.control.validation.iter().any(|res| !res.inside));
}

#[test]
fn cross_sectional_membership_is_checked_and_failed_starts_are_visible() {
    let surface = || chain(&JUMP, Purpose::Training, 0).unwrap();

    for invalid in [&[][..], &[1, 1], &[20], &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]] {
        assert!(matches!(surface().split(invalid, &|| false), Err(Rejection::Incompatible)));
    }

    let (train, score) = surface().split(&[2, 5], &|| false).unwrap();

    assert!(matches!(train.split(&[0], &|| false), Err(Rejection::Protected)));
    assert!(matches!(score.diffusion(0.20, BASE, &|| false), Err(Rejection::Protected)));

    let mut design = Design::european(EVENT);

    design.jump.settings.evaluations = 1;

    let report = surface().compare(&[0, 1], design, &|| false).unwrap();

    assert!(report.jump.best.is_none());
    assert!(report.jump.trials.iter().all(|trial| trial.outcome.is_err()));
    assert!(report.jump.validation.is_empty());
    assert!(report.control.best.is_some());
    assert!(surface().compare(&[0], design, &|| true).is_err());
}

#[test]
fn forward_strip_uses_only_visible_segments_and_never_extrapolates() {
    let facts = [1, 2, 2]
        .into_iter()
        .enumerate()
        .map(|(i, sequence)| Fact {
            key: Key { entity: 0, event: 10, sequence },
            revision: u64::from(i == 2),
            available: Time::new(
                if i == 2 {
                    11
                } else {
                    10
                },
                0,
            ),
        })
        .collect();

    let column = |id, values| Column {
        id: ColumnId(id),
        ty: Type::number(Domain::Int),
        values: Values::Integer(values),
        nulls: None,
    };

    let snapshot = Snapshot::prepare(
        Source(1),
        [1; 32],
        facts,
        vec![
            column(0, vec![20, 10, 10]),
            column(1, vec![40, 20, 20]),
            column(2, vec![500, -100, 100]),
        ],
        &|| false,
    )
    .unwrap();

    let sample = Sample {
        entity: 0,
        window: 10..11,
        known_at: Time::new(10, 0),
        purpose: Purpose::Training,
        policy: [1; 32],
        tick_seconds: 1.into(),
    };

    let prepare = |access: &dyn millrace_data::Access| {
        Curve::prepare(
            &snapshot,
            access,
            sample.clone(),
            [ColumnId(0), ColumnId(1), ColumnId(2)],
            2,
            &|| false,
        )
    };

    let strip = prepare(&|_, f: Fact| Some(f.available)).unwrap();

    assert_eq!(strip.rate(20).unwrap(), -0.01);
    assert_eq!(strip.rate(30).unwrap(), 0.02);
    assert_eq!(strip.rate(40).unwrap(), 0.03);
    assert!(strip.rate(10).is_err());
    assert!(strip.rate(41).is_err());
    assert!(prepare(&|_, f: Fact| (f.key.sequence == 1).then_some(f.available)).is_err());
}

/// Refit on both sides of each training quote. The Euclidean norm of
/// those responses checks the complete covariance including correlation.
#[test]
fn parameter_propagation_matches_independent_refits() {
    let fit = |prices: &[i64]| {
        chain(prices, Purpose::Training, 0)
            .unwrap()
            .compare(&[8, 1], Design::european(EVENT), &|| false)
            .unwrap()
            .regime
            .validation
    };

    let base = fit(&REGIME);
    let mut norm = [0_f64; 2];

    for i in 0..REGIME.len() {
        if i == 1 || i == 8 {
            continue;
        }

        let mut shifted = REGIME;

        shifted[i] += 1000;

        let up = fit(&shifted);

        shifted[i] -= 2000;

        let down = fit(&shifted);

        for j in 0..2 {
            // Bump is 1,000 / 50,000 of one half-spread.
            norm[j] = norm[j].hypot((up[j].price - down[j].price) / 0.04);
        }
    }

    for (row, measured) in base.iter().zip(norm) {
        let predicted = row.local_scale.unwrap();

        assert!((predicted - measured).abs() < 0.001 * measured, "{predicted} {measured}");
    }
}
