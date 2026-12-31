use super::*;
use millrace_data::{Namespace, Registry};
use millrace_import::Crosswalk;
use millrace_symbols::Encoding;
use std::sync::Arc;

const ACTIVE: ColumnId = ColumnId(2);
const COMPANIES: Namespace = Namespace([42; 32]);

fn dictionary(namespace: Namespace, keys: Vec<u64>, encoding: Encoding) -> Role {
    let registry = Registry::freeze(namespace, keys, 10, &|| false).unwrap();

    Role::Identity(Arc::new(Crosswalk::new(Arc::new(registry), encoding, 10, &|| false).unwrap()))
}

fn companies(namespace: Namespace, keys: Vec<u64>, north: usize) -> Mapping {
    let role = dictionary(
        namespace,
        keys,
        Encoding::Text([("N".into(), north), ("S".into(), north + 1)].into()),
    );

    Mapping {
        source: Source(9),
        context: [0; 32],
        fields: [
            ("company", role),
            ("tick", Role::Event),
            ("known", Role::Available),
            (
                "active",
                Role::Value {
                    id: ACTIVE,
                    ty: Type::Bool,
                    scale: None,
                    nullable: false,
                },
            ),
        ]
        .into_iter()
        .map(|(name, role)| Field { name: name.into(), role })
        .collect(),
    }
}

fn portfolio(mapping: &Mapping) -> Snapshot {
    let csv = "company,tick,known,active\nN,1,1,true\nN,13,16,false\nS,2,12,true\n";

    load(csv.as_bytes(), &Csv::default(), mapping, Limits::default(), &|| false).unwrap()
}

fn allow(_: Source, f: Fact) -> Option<Time> {
    Some(f.available)
}

#[test]
fn pinned_registry_and_vendor_codes_do_not_define_membership() {
    // Local zero means North on the text feed and South on the integer feed.
    let first = portfolio(&companies(COMPANIES, vec![101, 202], 0));
    let later = portfolio(&companies(COMPANIES, vec![42, 101, 202], 1));
    let other = portfolio(&companies(Namespace([43; 32]), vec![101, 202], 0));
    let mut quotes = mapping();

    quotes.fields.push(Field {
        name: "unrelated".into(),
        role: dictionary(COMPANIES, vec![202], Encoding::Integer([(0, 0), (8, 0), (9, 0)].into())),
    });

    let data = load(prices().as_slice(), &Parquet, &quotes, Limits::default(), &|| false).unwrap();

    let now = Time::new(20, 0);
    let north = first.view(now, &allow).asof(101, 12, None).unwrap().unwrap().member().unwrap();

    assert_ne!(first.fingerprint(), later.fingerprint());
    assert_eq!(later.view(now, &allow).window_member(north, 0, 20).unwrap().count(), 2);

    assert!(matches!(
        other.view(now, &allow).asof_member(north, 12, None),
        Err(millrace_data::Error::NamespaceMismatch)
    ));

    assert!(data.view(now, &allow).asof_member(north, 12, None).unwrap().is_none());

    let panel = |roster: &Snapshot, at: u64, as_of: u64| {
        let mut members = vec![];

        roster
            .view(now, &allow)
            .panel(
                ACTIVE,
                data.view(Time::new(as_of, 0), &allow),
                at,
                &mut 50,
                &|| false,
                |row, quote| {
                    members.push((row.fact().key.entity, quote.map(|q| q.fact().revision)));

                    Ok(())
                },
            )
            .unwrap();

        members
    };

    for roster in [&first, &later] {
        assert_eq!(panel(roster, 11, 11), [(101, None)]);
        assert_eq!(panel(roster, 13, 13), [(101, None), (202, Some(1))]);
        assert_eq!(panel(roster, 13, 16), [(202, Some(1))]);
        assert_eq!(panel(roster, 12, 16), [(101, None), (202, Some(1))]);
    }

    assert!(matches!(
        data.view(now, &allow).section(10, &mut 1, &|| false, |_| Ok(())),
        Err(millrace_data::Error::Limit)
    ));
}

#[test]
fn reject_invalid_dictionaries_and_unknown_external_identifiers() {
    assert!(Registry::freeze(COMPANIES, vec![3, 3], 2, &|| false).is_err());
    assert!(Registry::freeze(COMPANIES, vec![1, 3], 1, &|| false).is_err());

    let registry = Registry::freeze(COMPANIES, vec![1], 1, &|| false).unwrap();

    assert!(Crosswalk::new(registry.into(), Encoding::Integer([(0, 1)].into()), 5, &|| false).is_err());

    let csv = "company,tick,known,active\nZ,1,1,true\n";

    assert!(matches!(
        load(
            csv.as_bytes(),
            &Csv::default(),
            &companies(COMPANIES, vec![1, 3], 0),
            Limits::default(),
            &|| false
        ),
        Err(Error::Value { field: 0, row: 0 })
    ));
}
