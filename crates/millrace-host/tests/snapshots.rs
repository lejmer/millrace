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
    fixture(include_null, true)
}

fn fixture(include_null: bool, stats: bool) -> Vec<u8> {
    use parquet::file::properties::{EnabledStatistics, WriterProperties};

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

    let properties = WriterProperties::builder()
        .set_statistics_enabled(if stats {
            EnabledStatistics::Chunk
        } else {
            EnabledStatistics::None
        })
        .build();

    let mut file = SerializedFileWriter::new(&mut bytes, schema.into(), properties.into()).unwrap();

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

        for (name, version, price) in [
            ("Initial", 0, 10450),
            ("Revised", 1, 10100),
            ("Projected", 0, 10450),
        ] {
            let study = w.study("empirical.payoff", name, &|| false).unwrap().unwrap().unwrap();
            let prepared = millrace_host::empirical::prepare(dir.path(), &study.study, &|| false).unwrap();
            let spot = study.model().ports["spot"].0;

            let Producer::Observation { evidence: Some(r), .. } = &prepared.producers[&spot].0 else {
                panic!("expected a prepared observation");
            };

            assert_eq!(r.observations[0].revision, version);
            assert_eq!(r.value, ScalarValue::Ratio { numerator: price, denominator: 1 });

            let mut detached = prepared.clone().into_owned();

            detached.producers.get_mut(&spot).unwrap().0 = Producer::Fixed(r.value);

            assert!(millrace::study::analyze_information(study.model(), &detached).is_err());
            assert!(millrace_host::empirical::prepare(dir.path(), &detached, &|| false).is_err());

            let mut changed = prepared.into_owned();

            let Producer::Observation { query, .. } = &mut changed.producers.get_mut(&spot).unwrap().0 else {
                unreachable!()
            };

            // Even a later cutoff that happens to select the same value
            // must re-establish absence of an intervening revision.
            std::sync::Arc::make_mut(query).decision += 1;

            let backend = millrace_vm::BytecodeBackend { instruction_limit: 1_000_000 };

            millrace::study::check(study.model(), &study.study, &backend).unwrap();
            assert!(millrace::study::check(study.model(), &detached, &backend).is_err());
            assert!(millrace::study::check(study.model(), &changed, &backend).is_err());
        }
    }
}

#[test]
fn written_sample_reuses_one_snapshot_and_rejects_holdout_before_io() {
    use millrace_frontend::Workspace;
    use millrace_host::empirical::Training;
    use millrace_source::{SourceRevision, SourceSnapshot};

    let dir = tempfile::tempdir().unwrap();

    let code = include_str!("../../../examples/empirical/payoff.mr")
        .replace("data/prices.csv", "prices")
        .replace(
            "bind option.strike",
            r#"sample forecast
    {
        history: training = quotes.window(start = first, end = first_release);
        unseen: holdout = quotes.window(start = first_release, end = last);
    }

    bind option.strike"#,
        )
        .replace(
            "const expiry:",
            "const first: Instant = origin; const last: Instant = origin<Instant> + 20 seconds; const expiry:",
        );

    let source = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "study.mr", code).unwrap();
    let w = Workspace::standard().update(source).unwrap();
    let study = w.study("empirical.payoff", "Initial", &|| false).unwrap().unwrap().unwrap();

    let open = |name, t| {
        Training::open(
            dir.path(),
            &study.study,
            "forecast",
            name,
            millrace_data::Time::new(t, 0),
            &|| false,
        )
    };

    assert!(matches!(open("unseen",11), Err(issue) if issue.kind==millrace_diagnostics::IssueKind::Domain));

    let path = dir.path().join("prices");

    std::fs::write(&path,"event_tick,published_tick,sequence,version,last_price\n1,2,1,0,100\n5,6,2,0,105\n10,11,3,0,102\n10,12,3,1,103\n").unwrap();

    let initial = open("history", 11).unwrap();
    let revised = open("history", 12).unwrap();

    std::fs::remove_file(path).unwrap();

    let a = initial.series("price", &|| false).unwrap().log_returns().unwrap();
    let b = revised.series("price", &|| false).unwrap().log_returns().unwrap();

    assert_eq!(a.source.snapshot, b.source.snapshot);
    assert_ne!(a.source.selection, b.source.selection);
    assert!((a.result.fit.drift - 1.02_f64.ln() / 9.).abs() < 1e-14);
    assert!((b.result.fit.drift - 1.03_f64.ln() / 9.).abs() < 1e-14);
    assert!(initial.series("price", &|| false).unwrap().mean().is_ok());
}

fn directions() -> Vec<u8> {
    use parquet::data_type::{ByteArray, ByteArrayType};

    let schema = parse_message_type(
        "message trades {
        REQUIRED INT64 timestamp;
        REQUIRED INT64 published;
        OPTIONAL BINARY direction (UTF8);
    }",
    )
    .unwrap();

    let mut bytes = Vec::new();
    let mut file = SerializedFileWriter::new(&mut bytes, schema.into(), Default::default()).unwrap();
    let mut group = file.next_row_group().unwrap();

    for _ in 0..2 {
        let mut column = group.next_column().unwrap().unwrap();

        column.typed::<Int64Type>().write_batch(&[1, 2, 3], None, None).unwrap();
        column.close().unwrap();
    }

    let mut column = group.next_column().unwrap().unwrap();

    column
        .typed::<ByteArrayType>()
        .write_batch(&[ByteArray::from("B"), ByteArray::from("S")], Some(&[1, 0, 1]), None)
        .unwrap();

    column.close().unwrap();
    group.close().unwrap();
    file.close().unwrap();

    bytes
}

#[test]
fn enum_codes_decode_once_across_sources_and_unknown_values_fail() {
    use millrace_frontend::Workspace;
    use millrace_source::{SourceRevision, SourceSnapshot};

    let root = tempfile::tempdir().unwrap();
    let dir = root.path();

    let code = include_str!("../../../docs/language/examples/sides.mr").to_owned()
        + r#"
        model M { out x:int=1; }
        expt ReadTape {
            using Tape;
            model m:M;
            sample splits {
                a:training=trades.window(start=first,end=last);
                b:training=archive.window(start=first,end=last);
            }
            record m.x;
        }
        const first: Instant=origin;
        const last: Instant=origin<Instant> + 4 seconds;
    "#;

    let src = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "sides.mr", code).unwrap();
    let w = Workspace::standard().update(src).unwrap();
    let study = w.study("examples.sides", "ReadTape", &|| false).unwrap().unwrap().unwrap();
    let partitions = &study.study.samples["splits"];
    let open = |key: &str| millrace_host::empirical::load(dir, &partitions[key].source, &|| false);

    let csv = "timestamp,published,sign\n1,1,1\n2,2,\n3,3,-1\n";

    std::fs::write(dir.join("trades.csv"), csv).unwrap();
    std::fs::write(dir.join("trades.parquet"), directions()).unwrap();

    for key in ["a", "b"] {
        let snapshot = open(key).unwrap();
        let column = ColumnId(0);
        let ty = snapshot.ty(column).unwrap();
        let access = |_, f: Fact| Some(f.available);
        let rows = snapshot.view(Time::new(4, 0), &access).window(0, 0, 4).unwrap();

        let decoded = rows
            .map(|r| r.variant(column, ty).unwrap().map(|m| m.label.as_ref()))
            .collect::<Vec<_>>();

        assert_eq!(decoded, [Some("Buy"), None, Some("Sell")]);
    }

    std::fs::write(dir.join("trades.csv"), csv.replace("-1", "0")).unwrap();
    assert!(open("b").is_err());
}

#[test]
fn written_chain_columns_resolve_by_name_and_refits_need_no_file() {
    use millrace::calibration::{Columns, Market};
    use millrace_frontend::Workspace;
    use millrace_host::empirical::Training;
    use millrace_source::{SourceRevision, SourceSnapshot};

    let text = include_str!("../../../examples/empirical/payoff.mr")
        .replace(
            "scenario Expiry",
            r#"
        type ContractQuote {
            offer: int;
            bid: int;
            exercise: int;
            is_call: bool;
            maturity: int;
        }
        dataset Options: ContractQuote {
            key sequence: int;
            time timestamp: Instant;
            available published: Instant;
        }
        scenario Expiry"#,
        )
        .replace(
            "model option: Call;",
            r#"
            model option: Call;
            data chain: Options = Csv("chain.csv");
            sample calibration {
                surface: training = chain.window(start = expiry, end = first_release);
            }
        "#,
        );

    let source = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "study.mr", text).unwrap();
    let w = Workspace::standard().update(source).unwrap();
    let study = w.study("empirical.payoff", "Initial", &|| false).unwrap().unwrap().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chain.csv");

    std::fs::write(
        &path,
        "sequence,timestamp,published,is_call,exercise,maturity,bid,offer\n1,10,11,true,10000,31536011,1045,1046\n",
    )
    .unwrap();

    let training = Training::open(
        dir.path(),
        &study.study,
        "calibration",
        "surface",
        millrace_data::Time::new(11, 0),
        &|| false,
    )
    .unwrap();

    std::fs::remove_file(path).unwrap();

    let market = Market { spot: 10000., rate: 0.05, yield_rate: 0. };

    let columns = Columns {
        call: "is_call",
        strike: "exercise",
        bid: "bid",
        ask: "offer",
        expiry: "maturity",
    };

    let surface = training.surface(market, columns, &|| false).unwrap();
    let quote = surface.quotes()[0];

    assert_eq!(quote.contract.years, 1.);
    assert_eq!(quote.midpoint(), 1045.5);

    assert!(
        training
            .surface(market, Columns { bid: "is_call", ..columns }, &|| false)
            .is_err()
    );
}

#[test]
fn written_terms_drive_an_authorized_chain_and_paired_simulation() {
    use millrace_frontend::Workspace;
    use millrace_host::empirical::Training;
    use millrace_source::{SourceRevision, SourceSnapshot};

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/north");
    let mut w = Workspace::standard();

    for (i, file) in [
        "north.mr",
        "contracts.mr",
        "markets.mr",
        "payoffs.mr",
        "processes.mr",
    ]
    .iter()
    .enumerate()
    {
        let src = std::fs::read_to_string(root.join(file)).unwrap();
        let snapshot = SourceSnapshot::new(SourceRevision { file: i as u32 + 1, revision: 0 }, *file, src).unwrap();

        w = w.update(snapshot).unwrap();
    }

    let job = w.study("north", "Valuation", &|| false).unwrap().unwrap().unwrap();
    let training = Training::open(&root, &job.study, "surface", "chain", Time::new(1036800, 0), &|| false).unwrap();
    let result = training.calibrate(&w, "north", "terms", &|| false).unwrap();
    let params = &result.comparison.models[1].best().unwrap().parameters;

    assert!((params[0] - 0.18).abs() < 0.001);
    assert!((params[1] - 0.52).abs() < 0.001);

    // Independent Rust reference formulas on every strike and expiry.
    use millrace::calibration::Law;

    let event = result.comparison.event;

    for (i, model) in result.comparison.models.iter().enumerate() {
        let p = &model.best().unwrap().parameters;

        let law = match i {
            0 => Law::Diffusion { sigma: p[0] },
            1 => Law::Regime { event, base: p[0], high: p[1] },
            2 => Law::Jump { event, sigma: p[0], loss: p[1] },
            _ => unreachable!(),
        };

        for row in model.training.iter().chain(&model.validation) {
            let quote = row.quote;

            let reference = quote
                .market(result.market)
                .distribution(quote.contract, law)
                .unwrap()
                .analytic()
                .unwrap();

            assert!((reference.price - row.price).abs() < 1e-9);
        }
    }

    assert_eq!(result.market.spot, 10450.);
    assert_eq!(result.withheld, [2, 9]);
    assert!(result.simulate(256, 0, &|| true).is_err());

    let first = result.simulate(256, 42, &|| false).unwrap();
    let replay = result.simulate(256, 42, &|| false).unwrap();

    assert_eq!(first.len(), 4);

    for (a, b) in first.iter().zip(replay) {
        assert_eq!(a.report.difference.mean, b.report.difference.mean);
        assert!(a.report.difference.standard_error > 0.);
    }

    assert!(training.calibrate(&w, "north", "decision", &|| false).is_err());
}

#[path = "snapshots/providers.rs"]
mod providers;

#[test]
fn event_window_rechecks_rows_and_preserves_every_revision_across_groups() {
    use millrace_import_parquet::Window;

    for stats in [true, false] {
        let bytes = fixture(true, stats);
        let full = load(bytes.as_slice(), &Parquet, &mapping(), Limits::default(), &|| false).unwrap();

        for bounds in [0..10, 10..11, 11..14, 14..15, 10..15, 10..10] {
            let open = |window: Window, batch| {
                load(
                    bytes.as_slice(),
                    &window,
                    &mapping(),
                    Limits { batch, ..Default::default() },
                    &|| false,
                )
                .unwrap()
            };

            let fast = open(Window::new(bounds.clone()), 1);
            let slow = open(Window::new(bounds.clone()).without_pruning(), 64);

            assert_eq!(fast.fingerprint(), slow.fingerprint());

            for t in [10, 11, 12, 14] {
                let expected = full
                    .view(Time::new(t, 0), &|_, f: Fact| Some(f.available))
                    .window(0, bounds.start, bounds.end)
                    .unwrap()
                    .map(|r| (r.fact().revision, r.value(PRICE, &Type::number(Domain::Rational)).unwrap()))
                    .collect::<Vec<_>>();

                assert_eq!(read(&fast, t), expected);
            }
        }

        let limits = Limits { rows: 1, ..Default::default() };
        let narrow = load(bytes.as_slice(), &Window::new(0..10), &mapping(), limits, &|| false);

        if stats {
            assert!(read(&narrow.unwrap(), 20).is_empty());
        } else {
            assert!(matches!(narrow, Err(Error::Budget)));
        }
    }
}

#[path = "snapshots/timestamps.rs"]
mod timestamps;

#[path = "snapshots/identities.rs"]
mod identities;

#[path = "snapshots/indexed.rs"]
mod indexed;

#[test]
fn validate_quotes_and_admit_records_before_decoder_growth() {
    let decode = |s: &str| load(s.as_bytes(), &Csv::default(), &mapping(), Limits::default(), &|| false);

    for bad in ["\"104.50", "104\".50", "\"104.5\"0", "\"104.50\" "] {
        let input = format!("tick,release,unrelated,rev,price\r\n10,11,0,0,{bad}");

        assert!(
            matches!(decode(&input), Err(Error::Malformed { record: 1, column: 4 })),
            "{bad}"
        );
    }

    let unselected = CSV.replace("11,0,0", "11,x\"y,0");

    assert!(matches!(decode(&unselected), Err(Error::Malformed { record: 1, column: 2 })));

    // A quoted payload spans both a physical newline and decoder reads.
    let payload = format!("11,\"{},\r\n\"\"Hi\"\"\",0", "x".repeat(16500));
    let input = format!("\u{feff}{}", CSV.replace("11,0,0", &payload).replace("104.50", "\"104.50\""));

    assert_eq!(read(&decode(&input).unwrap(), 11), read(&decode(CSV).unwrap(), 11));

    let long = CSV.replace("11,0,0", &format!("11,\"{}\",0", "x".repeat(8 << 20)));
    let mut wide = String::new();

    for (row, line) in CSV.lines().enumerate() {
        wide.push_str(line);

        for i in 0..65536 {
            wide.push(',');

            if row == 0 {
                wide.push_str(&format!("extra{i}"));
            }
        }

        wide.push('\n');
    }

    for s in [&long, &wide] {
        assert_eq!(read(&decode(s).unwrap(), 11), read(&decode(CSV).unwrap(), 11));
    }
}

#[test]
fn filtered_parquet_failure_names_the_same_input_row_as_csv() {
    let mut fields = mapping();

    let Role::Value { nullable, .. } = &mut fields.fields[0].role else {
        unreachable!()
    };

    *nullable = false;

    let tape = prices();
    let window = millrace_import_parquet::Window::new(14..15);

    for result in [
        load(CSV.as_bytes(), &Csv::default(), &fields, Limits::default(), &|| false),
        load(tape.as_slice(), &window, &fields, Limits::default(), &|| false),
        load(tape.as_slice(), &window.without_pruning(), &fields, Limits::default(), &|| {
            false
        }),
    ] {
        assert!(matches!(result, Err(Error::Value { field: 0, row: 2 })), "{:?}", result.err());
    }
}

#[test]
fn unsigned_result_keys_must_fit_the_checked_projection() {
    let schema = parse_message_type(
        "message tape {
        REQUIRED INT64 tick (UINT_64);
        REQUIRED INT64 release (UINT_64);
        REQUIRED INT64 rev (UINT_64);
        REQUIRED INT64 price (DECIMAL(12,2));
    }",
    )
    .unwrap();

    let mut bytes = Vec::new();
    let mut file = SerializedFileWriter::new(&mut bytes, schema.into(), Default::default()).unwrap();
    let mut group = file.next_row_group().unwrap();

    for values in [[10, 11], [11, i64::MIN], [0, 0], [10450, 10100]] {
        let mut column = group.next_column().unwrap().unwrap();

        column.typed::<Int64Type>().write_batch(&values, None, None).unwrap();
        column.close().unwrap();
    }

    group.close().unwrap();
    file.close().unwrap();

    let decode =
        |reader: &dyn millrace_import::Reader| load(bytes.as_slice(), reader, &mapping(), Limits::default(), &|| false);

    assert!(matches!(decode(&Parquet), Err(Error::Value { field: 1, row: 1 })));

    let first = decode(&millrace_import_parquet::Window::new(10..11)).unwrap();

    let reference = load(CSV.as_bytes(), &Csv::default(), &mapping(), Limits::default(), &|| false).unwrap();

    assert_eq!(read(&first, 12), read(&reference, 11));
}
