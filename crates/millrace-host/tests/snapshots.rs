use millrace_core::ColumnId;
use millrace_data::{Fact, Snapshot, Source, Time};
use millrace_host::snapshots::Format;
use millrace_import::{Error, Field, Limits, Mapping, Role, load};
use millrace_import_csv::Csv;
use millrace_import_parquet::Parquet;
use millrace_symbols::{Domain, ScalarValue, Type};
use parquet::{data_type::Int64Type, file::writer::SerializedFileWriter, schema::parser::parse_message_type};
use std::path::Path;

const PRICE: ColumnId = ColumnId(1);
const CSV: &str = "tick,release,unrelated,rev,price\n10,11,0,0,104.50\n10,12,8,1,101.000\n14,14,9,0,\n";

fn mapping() -> Mapping {
    Mapping {
        source: Source(8),
        context: [0; 32],
        fields: [
            (
                "price",
                Role::Value {
                    id: PRICE,
                    ty: Type::number(Domain::Rational),
                    scale: Some(2),
                    nullable: true,
                },
            ),
            ("release", Role::Available),
            ("tick", Role::Event),
            ("rev", Role::Revision),
        ]
        .into_iter()
        .map(|(name, role)| Field { name: name.into(), role })
        .collect(),
    }
}

fn prices() -> Vec<u8> {
    encode_prices(true)
}

fn encode_prices(include_null: bool) -> Vec<u8> {
    let schema = parse_message_type(
        "message prices {
        REQUIRED INT64 tick;
        REQUIRED INT64 release;
        REQUIRED INT64 unrelated;
        REQUIRED INT64 rev;
        OPTIONAL INT64 price (DECIMAL(12,2));
    }",
    )
    .unwrap();

    let mut bytes = Vec::new();
    let mut file = SerializedFileWriter::new(&mut bytes, schema.into(), Default::default()).unwrap();

    for (a, b) in [
        (0, 1),
        (
            1,
            if include_null {
                3
            } else {
                2
            },
        ),
    ] {
        let mut group = file.next_row_group().unwrap();

        for data in [[10, 10, 14], [11, 12, 14], [0, 8, 9], [0, 1, 0]] {
            let mut column = group.next_column().unwrap().unwrap();

            column.typed::<Int64Type>().write_batch(&data[a..b], None, None).unwrap();
            column.close().unwrap();
        }

        let mut column = group.next_column().unwrap().unwrap();

        column
            .typed::<Int64Type>()
            .write_batch(&[10450, 10100][a..b.min(2)], Some(&[1, 1, 0][a..b]), None)
            .unwrap();

        column.close().unwrap();
        group.close().unwrap();
    }

    file.close().unwrap();

    bytes
}

fn read(data: &Snapshot, tick: u64) -> Vec<(u32, Option<ScalarValue>)> {
    data.view(Time::new(tick, 0), &|_, f: Fact| Some(f.available))
        .window(0, 0, 20)
        .unwrap()
        .map(|row| (row.fact().revision, row.value(PRICE, &Type::number(Domain::Rational)).unwrap()))
        .collect()
}

#[test]
fn projection_matches_across_row_groups_nulls_and_batch_sizes() {
    let encoded = prices();

    for batch in [1, 2, 64] {
        let limits = Limits { batch, ..Default::default() };
        let csv = load(CSV.as_bytes(), &Csv::default(), &mapping(), limits, &|| false).unwrap();
        let parquet = load(&encoded[..], &Parquet, &mapping(), limits, &|| false).unwrap();

        for t in [10, 11, 12, 14] {
            assert_eq!(read(&csv, t), read(&parquet, t));
        }

        assert_eq!(
            read(&parquet, 14),
            [
                (1, Some(ScalarValue::Ratio { numerator: 10100, denominator: 100 })),
                (0, None)
            ]
        );

        assert_ne!(csv.fingerprint(), parquet.fingerprint());
    }
}

#[test]
fn pin_content_even_if_path_and_layout_are_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let path = Path::new("quotes.csv");

    let open = || {
        Format::Csv(Csv::default())
            .open(dir.path(), path, &mapping(), Limits::default(), &|| false)
            .unwrap()
    };

    std::fs::write(dir.path().join(path), CSV).unwrap();

    let old = open();

    std::fs::write(dir.path().join(path), CSV.replace("101.000", "101.010")).unwrap();

    let new = open();

    assert!(old.verify(new.fingerprint()).is_err());
    assert_eq!(read(&old, 11), read(&new, 11));
    assert_ne!(read(&old, 12), read(&new, 12));
}

#[test]
fn precision_and_budget_fail_closed() {
    let decode = |s: &str| load(s.as_bytes(), &Csv::default(), &mapping(), Limits::default(), &|| false);

    for value in ["104.501", "NaN", "1e4", "92233720368547758.08"] {
        assert!(matches!(
            decode(&CSV.replace("104.50", value)),
            Err(Error::Value { row: 0, field: 0 })
        ));
    }

    assert!(matches!(decode(&CSV.replace("unrelated", "tick")), Err(Error::Schema)));

    let limits = Limits { rows: 2, ..Default::default() };

    assert!(matches!(
        load(CSV.as_bytes(), &Csv::default(), &mapping(), limits, &|| false),
        Err(Error::Budget)
    ));

    assert!(matches!(
        load(&prices()[..], &Parquet, &mapping(), limits, &|| false),
        Err(Error::Budget)
    ));

    assert!(matches!(
        load(&prices()[..], &Parquet, &mapping(), Limits::default(), &|| true),
        Err(Error::Cancelled)
    ));
}

#[test]
fn written_sources_produce_identical_storage_units_and_vintages() {
    use millrace_frontend::Workspace;
    use millrace_model_ir::study::Producer;
    use millrace_source::{SourceRevision, SourceSnapshot};

    let dir = tempfile::tempdir().unwrap();

    let code = include_str!("../../../examples/empirical/payoff.mr")
        .replace("key sequence: int;", "")
        .replace("version: int;", "rev: int;")
        .replace("last_price", "price")
        .replace("published_tick", "release")
        .replace("event_tick", "tick")
        .replace("data/prices.csv", "prices");

    for format in ["Parquet", "Csv"] {
        let text = code.replace("Csv(", &format!("{format}("));
        let source = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "study.mr", text).unwrap();
        let w = Workspace::standard().update(source).unwrap();

        let bytes = if format == "Parquet" {
            encode_prices(false)
        } else {
            CSV.lines().take(3).collect::<Vec<_>>().join("\n").into_bytes()
        };

        std::fs::write(dir.path().join("prices"), bytes).unwrap();

        for (name, version, price) in [("Initial", 0, 10450), ("Revised", 1, 10100)] {
            let study = w.study("empirical.payoff", name, &|| false).unwrap().unwrap().unwrap();
            let prepared = millrace_host::empirical::prepare(dir.path(), &study.study, &|| false).unwrap();
            let spot = study.model().ports["spot"].0;

            let Producer::Observation { evidence: Some(r), .. } = &prepared.producers[&spot].0 else {
                panic!("expected a prepared observation");
            };

            assert_eq!(r.revision, version);
            assert_eq!(r.value, ScalarValue::Ratio { numerator: price, denominator: 1 });
        }
    }
}
