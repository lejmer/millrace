use millrace_core::ColumnId;
use millrace_data::{Column, Fact, Key, Snapshot, Source, Time, Values};
use millrace_model_ir::data::Purpose;
use millrace_numerics::Rational;
use millrace_studies::estimation::{Error, Sample};
use millrace_symbols::{Domain, Type};

fn data() -> Snapshot {
    let facts = [(1, 1, 0), (2, 2, 0), (2, 10, 1), (6, 6, 0), (9, 9, 0)].map(|(event, issued, revision)| Fact {
        key: Key { entity: 1, event, sequence: 0 },
        revision,
        available: Time::new(issued, 0),
    });

    let col = |id, v| Column {
        id: ColumnId(id),
        ty: Type::number(Domain::Int),
        values: Values::Integer(v),
        nulls: None,
    };

    Snapshot::prepare(
        Source(1),
        [0; 32],
        facts.to_vec(),
        vec![
            col(1, vec![100, 200, 125, 100, 999]),
            col(2, vec![201, 401, 251, 201, 1999]),
        ],
        &|| false,
    )
    .unwrap()
}

fn sample() -> Sample {
    Sample {
        entity: 1,
        window: 1..9,
        known_at: Time::new(8, 0),
        purpose: Purpose::Training,
        policy: [1; 32],
        tick_seconds: 1.into(),
    }
}

#[test]
fn historical_controls_align_vintages_and_skip_future_rows() {
    let source = data();
    let access = |_, f: Fact| Some(f.available);
    let read = |s: Sample, id| s.prepare(&source, &access, ColumnId(id), 3, &|| false).unwrap();
    let x = read(sample(), 1);
    let y = read(sample(), 2);
    let mean = x.mean().unwrap();

    assert!((mean.result.value - 400. / 3.).abs() < 1e-12);
    assert_eq!(mean.evaluations, 3);
    assert_eq!(mean.source.snapshot, source.fingerprint());

    let fit = y.regress(&x, [-3., 3.]).unwrap().result.fit;

    assert!((fit.slope - 2.).abs() < 1e-13);
    assert!((fit.intercept - 1.).abs() < 1e-12);
    assert!(fit.residual_sum < 1e-20);

    let constrained = y.regress(&x, [0., 1.5]).unwrap().result.fit;

    assert!(constrained.constrained);
    assert!(constrained.slope_se.is_none());

    let report = x.log_returns().unwrap();

    assert_eq!(report.result.fit.elapsed_seconds, 5.);
    assert_eq!(report.result.drift_type, Type::rate());
    assert_eq!(report.result.fit.drift, 0.);
    assert!((report.result.fit.volatility - 2_f64.ln() * 0.625_f64.sqrt()).abs() < 1e-13);

    let updated = read(Sample { known_at: Time::new(10, 0), ..sample() }, 1);

    assert!(matches!(y.regress(&updated, [-3., 3.]), Err(Error::Alignment)));
    assert_ne!(updated.log_returns().unwrap().result.fit, report.result.fit);
    assert_eq!(x.points().nth(1), Some((2, Rational::from(200))));
}

#[test]
fn never_train_on_restricted_outcomes_or_truncated_samples() {
    let source = data();
    let access = |_, f: Fact| Some(f.available);

    for purpose in [Purpose::Validation, Purpose::Holdout] {
        let s = Sample { purpose, ..sample() };

        assert!(matches!(
            s.prepare(&source, &access, ColumnId(1), 8, &|| false),
            Err(Error::Protected)
        ));
    }

    assert!(matches!(
        sample().prepare(&source, &access, ColumnId(1), 2, &|| false),
        Err(Error::Limit)
    ));

    assert!(matches!(
        sample().prepare(&source, &access, ColumnId(1), 5, &|| true),
        Err(Error::Cancelled)
    ));
}
