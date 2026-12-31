use millrace_core::ColumnId;
use millrace_data::{Column, Error, Fact, Key, Snapshot, Source, Time, Values};
use millrace_symbols::{Domain, ScalarValue, Type};

const CPI: ColumnId = ColumnId(1);

fn key(day: u64) -> Key {
    Key { entity: 7, event: day, sequence: 0 }
}

fn fact(day: u64, publication: u64, revision: u64) -> Fact {
    Fact {
        key: key(day),
        revision,
        available: Time::new(publication, 0),
    }
}

fn build(facts: Vec<Fact>, values: Vec<i64>) -> Result<Snapshot, Error> {
    Snapshot::prepare(
        Source(1),
        [0; 32],
        facts,
        vec![Column {
            id: CPI,
            ty: Type::number(Domain::Rational),
            values: Values::Decimal { coefficients: values, scale: 3 },
            nulls: None,
        }],
        &|| false,
    )
}

#[test]
fn revision_order_uses_the_complete_counter() {
    let high = u64::from(u32::MAX) + 1;
    let data = build(vec![fact(31, 45, 1), fact(31, 73, high)], vec![23, 21]).unwrap();
    let access = |_, f: Fact| Some(f.available);
    let view = data.view(Time::new(73, 0), &access);

    assert_eq!(view.exact(key(31)).unwrap().fact().revision, high);
}

#[test]
fn vintage_is_relative_to_delivery_and_never_looks_ahead() {
    let releases = |new| build(vec![fact(31, 45, 0), fact(31, 73, 1)], vec![23, new]).unwrap();
    let data = releases(21);
    let revised = releases(17);

    assert_eq!(revised.verify(data.fingerprint()), Err(Error::Changed));

    for snapshot in [&data, &revised] {
        let delayed = |_, f: Fact| Some(Time::new(f.available.tick, 1));
        let view = snapshot.view(Time::new(73, 0), &delayed);

        assert!(view.known_at(Time::new(31, 0)).exact(key(31)).is_none());
        assert_eq!(view.window(7, 31, 32).unwrap().count(), 1);
        assert_eq!(view.window(7, 0, 31).unwrap().count(), 0);

        let feb = view.known_at(Time::new(51, 0)).known_at(Time::new(100, 0));
        let initial = feb.asof(7, 31, None).unwrap().unwrap();

        assert_eq!(initial.available(), Time::new(45, 1));

        assert_eq!(
            initial.value(CPI, &Type::number(Domain::Rational)).unwrap(),
            Some(ScalarValue::Ratio { numerator: 23, denominator: 1000 })
        );

        assert_eq!(view.exact(key(31)).unwrap().fact().revision, 0);
        assert!(matches!(view.asof(7, 51, Some(19)), Err(Error::Stale(_))));
    }

    let delivered = |_, f: Fact| Some(f.available);
    let latest = data.view(Time::new(73, 1), &delivered).exact(key(31)).unwrap();

    assert_eq!(
        latest.value(CPI, &Type::number(Domain::Rational)).unwrap(),
        Some(ScalarValue::Ratio { numerator: 21, denominator: 1000 })
    );
}

#[test]
fn no_hidden_cardinality_or_ineligible_correction() {
    let mut second = fact(2, 1, 0);

    second.key.sequence = 1;

    let data = build(vec![fact(2, 1, 0), fact(2, 2, 1), second, fact(3, 8, 0)], vec![5, 7, 9, 10]).unwrap();
    let allow = |_, f: Fact| (f.revision == 0).then_some(f.available);
    let v = data.view(Time::new(2, 0), &allow);

    assert_eq!(v.asof(7, 3, None).unwrap().unwrap().fact(), second);

    assert_eq!(
        v.window(7, 0, 5).unwrap().map(|x| x.fact()).collect::<Vec<_>>(),
        [fact(2, 1, 0), second]
    );

    assert!(
        data.view(Time::new(9, 0), &|_, _| None)
            .window(7, 0, 6)
            .unwrap()
            .next()
            .is_none()
    );
}

#[test]
fn invalid_inputs_never_publish() {
    let a = fact(2, 2, 0);

    assert!(matches!(build(vec![a, a], vec![0, 1]), Err(Error::Duplicate(1))));
    assert!(matches!(build(vec![a, fact(1, 3, 0)], vec![0, 1]), Err(Error::Disorder(1))));
    assert!(matches!(build(vec![a], vec![]), Err(Error::InvalidColumn(CPI))));

    assert!(matches!(
        Snapshot::prepare(Source(1), [0; 32], vec![], vec![], &|| true),
        Err(Error::Cancelled)
    ));
}

#[test]
fn nullable_values_do_not_fall_back_to_an_older_revision() {
    let ty = Type::number(Domain::Int);

    let data = Snapshot::prepare(
        Source(4),
        [0; 32],
        vec![fact(1, 1, 0), fact(1, 2, 1)],
        vec![Column {
            id: CPI,
            ty: ty.clone(),
            values: Values::Integer(vec![0, 0]),
            nulls: Some(vec![2]),
        }],
        &|| false,
    )
    .unwrap();

    let view = data.view(Time::new(2, 0), &|_, f: Fact| Some(f.available));

    assert_eq!(view.window(7, 0, 3).unwrap().size_hint(), (0, None));
    assert_eq!(view.exact(key(1)).unwrap().value(CPI, &ty).unwrap(), None);

    assert_eq!(
        view.known_at(Time::new(1, 0)).exact(key(1)).unwrap().value(CPI, &ty).unwrap(),
        Some(ScalarValue::Integer(0))
    );
}

#[test]
fn lookup_does_not_consult_delivery_outside_authorised_window() {
    let data = build(vec![fact(2, 1, 0), fact(3, 2, 0)], vec![5, 7]).unwrap();

    let access = |_, f: Fact| {
        assert_eq!(f.key.event, 3);

        None
    };

    let view = data.view(Time::new(4, 0), &access);

    assert!(view.asof_from(7, 3, 4, None).unwrap().is_none());
    assert!(view.asof_from(7, 3, 2, None).unwrap().is_none());
}

#[test]
fn forward_cursor_groups_visible_revisions_and_rechecks_seek_hints() {
    use millrace_data::ScanHint;

    let mut later = fact(2, 2, 0);

    later.key.sequence = 3;

    let source = build(
        vec![
            fact(1, 1, 0),
            fact(1, 8, 1),
            fact(2, 2, 0),
            later,
            fact(3, 10, 0),
        ],
        vec![10, 11, 20, 21, 30],
    )
    .unwrap();

    let access = |_, f: Fact| Some(f.available);
    let view = source.view(Time::new(4, 0), &access);
    let mut hint = ScanHint::default();
    let mut work = 5;
    let mut after = None;

    for expected in [fact(1, 1, 0), fact(2, 2, 0), later] {
        let item = view.next_bounded(7, 1, 3, after, &mut hint, &mut work).unwrap().unwrap();

        assert_eq!(item.fact(), expected);
        after = Some((expected.key.event, expected.key.sequence));
    }

    assert!(view.next_bounded(7, 1, 3, after, &mut hint, &mut work).unwrap().is_none());
    assert_eq!(work, 0);

    // Rewind with an incompatible cached position.
    let cursor = Some((1, 0));

    assert!(matches!(
        view.next_bounded(7, 1, 3, cursor, &mut hint, &mut work),
        Err(Error::Limit)
    ));

    let item = view.next_bounded(7, 1, 3, cursor, &mut hint, &mut 2).unwrap().unwrap();

    assert_eq!(item.fact(), fact(2, 2, 0));
}
