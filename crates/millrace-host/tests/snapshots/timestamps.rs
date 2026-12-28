use super::{Error, Field, Limits, Mapping, Parquet, Role, Source, Time, load};
use millrace::Rational;
use millrace_data::Fact;
use millrace_host::snapshots::utc_clock;
use millrace_import_parquet::Window;
use millrace_symbols::time::{Coordinate, Grid};
use parquet::{data_type::Int64Type, file::writer::SerializedFileWriter, schema::parser::parse_message_type};

fn data(unit: &str, adjusted: bool, rate: i64, extra: i64) -> Vec<u8> {
    let schema = parse_message_type(&format!(
        "message ticks {{
        REQUIRED INT64 event (TIMESTAMP({unit},{adjusted}));
        REQUIRED INT64 available (TIMESTAMP({unit},{adjusted}));
    }}"
    ))
    .unwrap();

    let mut bytes = Vec::new();
    let mut file = SerializedFileWriter::new(&mut bytes, schema.into(), Default::default()).unwrap();
    let mut group = file.next_row_group().unwrap();

    for second in [1483228799, 1483228800] {
        let mut column = group.next_column().unwrap().unwrap();

        column
            .typed::<Int64Type>()
            .write_batch(&[second * rate + extra], None, None)
            .unwrap();

        column.close().unwrap();
    }

    group.close().unwrap();
    file.close().unwrap();

    bytes
}

fn mapping() -> Mapping {
    Mapping {
        source: Source(8),
        context: [0; 32],
        fields: vec![
            Field { name: "event".into(), role: Role::Event },
            Field { name: "available".into(), role: Role::Available },
        ],
    }
}

#[test]
fn utc_adjusted_columns_share_civil_rules_and_survive_a_leap_boundary() {
    let origin = Coordinate::seconds(1483228835);

    for (unit, rate) in [
        ("MILLIS", 1000),
        ("MICROS", 1_000_000),
        ("NANOS", 1_000_000_000),
    ] {
        let bytes = data(unit, true, rate, 1);
        let grid = Grid::new(Rational::new(1, rate).unwrap()).unwrap();
        let clock = utc_clock(origin, grid).unwrap();
        let reader = clock.reader(Some(Window::new(1..2)));
        let snapshot = load(bytes.as_slice(), &reader, &mapping(), Limits::default(), &|| false).unwrap();

        let at = |tick| {
            snapshot
                .view(Time::new(tick, 0), &|_, f: Fact| Some(f.available))
                .window(0, 0, 10)
                .unwrap()
                .next()
                .map(|row| row.fact())
        };

        let release = 2 * rate as u64 + 1;

        assert!(at(release - 1).is_none());

        let selected = at(release).unwrap();

        assert_eq!(selected.key.event, 1);
        assert_eq!(selected.available.tick, release);

        let coarse = utc_clock(origin, Grid::new(1.into()).unwrap()).unwrap().reader(None);

        assert!(matches!(
            load(bytes.as_slice(), &coarse, &mapping(), Limits::default(), &|| false),
            Err(Error::Value { .. })
        ));

        assert!(matches!(
            load(bytes.as_slice(), &Parquet, &mapping(), Limits::default(), &|| false),
            Err(Error::Field(_))
        ));
    }
}

#[test]
fn local_clock_readings_cannot_be_used_as_instants() {
    let clock = utc_clock(Coordinate::seconds(0), Grid::new(1.into()).unwrap())
        .unwrap()
        .reader(None);

    let read = |utc| {
        load(
            data("MILLIS", utc, 1000, 0).as_slice(),
            &clock,
            &mapping(),
            Limits::default(),
            &|| false,
        )
    };

    assert!(matches!(read(false), Err(Error::Field(_))));
    assert!(read(true).is_ok());
}
