use millrace_core::ColumnId;
use millrace_data::{Column, Fact, Key, Snapshot, Source, Time, Values};
use millrace_model_ir::data::Purpose;
use millrace_studies::{
    estimation::{Error, Sample},
    forecast::{Horizon, Plan, Report},
};
use millrace_symbols::{Domain, Type};

fn data(first: i64, late: i64, publication: u64) -> Snapshot {
    let facts = [
        (1, 1, 0),
        (2, 2, 0),
        (3, 3, 0),
        (3, 7, 1),
        (5, publication, 0),
        (5, 8, 1),
        (9, 10, 0),
    ]
    .map(|(event, published, revision)| Fact {
        key: Key { entity: 0, event, sequence: 0 },
        revision,
        available: Time::new(published, 0),
    });

    let col = Column {
        id: ColumnId(0),
        ty: Type::number(Domain::Int),
        values: Values::Integer(vec![100, 120, 110, late, first, 115, 117]),
        nulls: None,
    };

    Snapshot::prepare(Source(1), [0; 32], facts.to_vec(), vec![col], &|| false).unwrap()
}

fn plan() -> Plan {
    Plan {
        training: Sample {
            entity: 0,
            window: 1..4,
            known_at: Time::new(3, 0),
            purpose: Purpose::Training,
            policy: [0; 32],
            tick_seconds: 1.into(),
        },
        outcomes: 5..11,
        purpose: Purpose::Holdout,
        scored_at: Time::new(10, 0),
        schedule: vec![
            Horizon { anchor: 3, decision: Time::new(4, 0), target: 5 },
            Horizon { anchor: 5, decision: Time::new(6, 0), target: 9 },
        ],
    }
}

fn run(p: &Plan, s: &Snapshot) -> Result<Report, Error> {
    p.run(s, &|_, f: Fact| Some(f.available), ColumnId(0), 10, &|| false)
}

#[test]
fn no_revision_or_holdout_value_can_refit_the_frozen_law() {
    let first = run(&plan(), &data(112, 1, 6)).unwrap();
    let changed = run(&plan(), &data(120, 500, 6)).unwrap();

    assert_eq!(first.estimate.result.fit, changed.estimate.result.fit);
    assert_eq!(first.cases[0], changed.cases[0]);
    assert_eq!(first.cases[1].prediction, changed.cases[1].prediction);
    assert_ne!(first.cases[1].score, changed.cases[1].score);

    let initial = first.cases[0].prediction.unwrap();
    let score = first.cases[0].score.unwrap();

    assert_eq!(initial.anchor.revision, 0);
    assert!((initial.expected_log_return - 1.10f64.ln()).abs() < 1e-14);
    assert_eq!(score.outcome.revision, 1);
    assert!((score.observed - (115f64 / 110.).ln()).abs() < 1e-14);
    assert!(score.squared_error > score.persistence_error);
    assert_eq!(first.cases[1].prediction.unwrap().anchor.revision, 0);
}

#[test]
fn schedules_preserve_missing_cases_and_reject_leaks_or_overlapping_returns() {
    let mut p = plan();

    p.scored_at = Time::new(9, 0);

    let output = run(&p, &data(112, 100, 7)).unwrap();

    assert!(output.cases[1].prediction.is_none());

    let output = run(&p, &data(112, 100, 6)).unwrap();

    assert!(output.cases[1].prediction.is_some());
    assert!(output.cases[1].score.is_none());
    assert!(matches!(run(&p, &data(112, 100, 4)), Err(Error::Protected)));

    p.schedule[1].anchor = 3;
    assert!(matches!(run(&p, &data(112, 100, 6)), Err(Error::Alignment)));
    p.schedule[1].anchor = 5;
    p.training.window.end = 6;
    assert!(matches!(run(&p, &data(112, 100, 6)), Err(Error::Protected)));
}

#[test]
fn refits_only_include_released_history_through_the_anchor() {
    use millrace_studies::forecast::Refit;

    let walk = |p: &Plan, first, late, publication, width, gap, limit| {
        p.walk_forward(
            &data(first, late, publication),
            &|_, f: Fact| Some(f.available),
            ColumnId(0),
            Refit { width, gap },
            limit,
            &|| false,
        )
    };

    let mut p = plan();

    p.outcomes.start = 4;
    assert!(matches!(walk(&p, 112, 1, 6, None, 0, 20), Err(Error::Protected)));
    p.purpose = Purpose::Validation;

    let a = walk(&p, 112, 1, 6, None, 0, 10).unwrap();
    let b = walk(&p, 114, 500, 6, None, 0, 10).unwrap();

    assert_eq!(a.folds[0], b.folds[0]);
    assert_eq!(a.cases[0], b.cases[0]);
    assert_eq!(a.folds[1].window, 1..6);
    assert_eq!(a.folds[1].fit.increments, 3);
    assert_ne!(a.folds[1].fit, b.folds[1].fit);
    assert_eq!(a.folds, walk(&p, 112, 999, 6, None, 0, 10).unwrap().folds);
    assert!(matches!(walk(&p, 112, 1, 6, None, 0, 9), Err(Error::Limit)));

    let delayed = walk(&p, 112, 1, 7, None, 0, 10).unwrap();

    assert_eq!(delayed.folds[0].fit, delayed.folds[1].fit);
    assert!(delayed.cases[1].prediction.is_none());

    let rolling = walk(&p, 112, 1, 6, Some(4), 0, 10).unwrap();

    assert_eq!(rolling.folds[1].window, 2..6);
    assert_eq!(rolling.folds[1].fit.increments, 2);

    p.schedule.remove(0);

    let gapped = walk(&p, 112, 1, 6, None, 2, 10).unwrap();

    assert_eq!(gapped.folds[0].window, 1..4);
    assert_eq!(gapped.folds[0].fit, a.folds[0].fit);
    p.outcomes.start = 5;
    assert!(matches!(walk(&p, 112, 1, 6, None, 0, 20), Err(Error::Protected)));
}
