//! Generate a real, flat Parquet tape. Set MILLRACE_HISTORY_GROUPS=2560
//! to write 10 GiB of physical column values to an anonymous temporary file.
use millrace::pricing::{Coupling, Experiment};
use millrace_core::ColumnId;
use millrace_data::{Fact, Source, Time};
use millrace_import::{Field, Limits, Mapping, Role, load_indexed};
use millrace_import_parquet::Window;
use millrace_numerics::statistics::pricing::{Contract, Event, Law, Market, Side};
use millrace_symbols::{Domain, ScalarValue, Type, dynamics::Realisation};
use parquet::{
    data_type::Int64Type,
    file::{
        properties::{EnabledStatistics, WriterProperties},
        writer::SerializedFileWriter,
    },
    schema::parser::parse_message_type,
};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::alloc::System;
use std::fs::File;
use std::time::Instant;

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const ROWS: usize = 131072;

fn generate(groups: usize) -> File {
    let schema = parse_message_type(
        "message tape {
        REQUIRED INT64 event;
        REQUIRED INT64 available;
        REQUIRED INT64 price;
        REQUIRED INT64 volume;
    }",
    )
    .unwrap();

    let props = WriterProperties::builder()
        .set_dictionary_enabled(false)
        .set_statistics_enabled(EnabledStatistics::Chunk)
        .build();

    let mut writer = SerializedFileWriter::new(tempfile::tempfile().unwrap(), schema.into(), props.into()).unwrap();
    let mut buffer = vec![0; ROWS];

    for i in 0..groups {
        let mut group = writer.next_row_group().unwrap();

        for field in 0..4 {
            for (j, slot) in buffer.iter_mut().enumerate() {
                let tick = (i * ROWS + j) as i64;

                *slot = match field {
                    0 => tick,
                    1 => tick + 1,
                    2 => 10000 + tick % 127,
                    _ => 1 + (tick * 31) % 997,
                };
            }

            let mut column = group.next_column().unwrap().unwrap();

            column.typed::<Int64Type>().write_batch(&buffer, None, None).unwrap();
            column.close().unwrap();
        }

        group.close().unwrap();
    }

    writer.into_inner().unwrap()
}

fn experiment(spot: f64, samples: u64) -> Experiment {
    Experiment {
        market: Market { spot, rate: 0.03, yield_rate: 0.01 },
        contract: Contract { side: Side::Call, strike: 110., years: 1. },
        baseline: Law::Diffusion { sigma: 0.18 },
        alternative: Law::Jump {
            sigma: 0.18,
            event: Event { probability: 0.25, years: 0.2 },
            loss: 0.24,
        },
        coupling: Coupling::Common,
        key: 15,
        root: Realisation { seed: 314159, replicate: 23, group: 0 },
        samples,
    }
}

fn main() {
    let groups = std::env::var("MILLRACE_HISTORY_GROUPS").map_or(4, |s| s.parse::<usize>().unwrap());

    assert!((1..=3072).contains(&groups));

    let ty = Type::number(Domain::Int);

    let mapping = Mapping {
        source: Source(1),
        context: [0; 32],
        fields: [
            ("event", Role::Event),
            ("available", Role::Available),
            (
                "price",
                Role::Value {
                    id: ColumnId(1),
                    ty: ty.clone(),
                    scale: None,
                    nullable: false,
                },
            ),
        ]
        .into_iter()
        .map(|(name, role)| Field { name: name.to_string(), role })
        .collect(),
    };

    let start = Instant::now();
    let file = generate(groups);
    let length = file.metadata().unwrap().len();
    let end = (groups * ROWS) as u64;

    println!("generated_bytes={length} rows={end} elapsed={:?}", start.elapsed());

    let stopped = || false;

    let limits = Limits {
        bytes: length.try_into().unwrap(),
        rows: ROWS,
        ..Limits::default()
    };

    let region = Region::new(ALLOCATOR);
    let start = Instant::now();
    let snapshot = load_indexed(file, &Window::new(end - 4096..end), &mapping, limits, &stopped).unwrap();
    let stats = region.change();

    println!(
        "capture={:?} allocations={} retained={}",
        start.elapsed(),
        stats.allocations,
        stats.bytes_allocated - stats.bytes_deallocated
    );

    let view = snapshot.view(Time::new(end, 0), &|_, f: Fact| Some(f.available));

    assert_eq!(view.window(0, 0, end).unwrap().count(), 4096);

    let row = view.asof(0, end, Some(1)).unwrap().unwrap();

    let Some(ScalarValue::Integer(cents)) = row.value(ColumnId(1), &ty).unwrap() else {
        panic!()
    };

    assert_eq!(cents as u64, 10000 + (end - 1) % 127);

    for n in [1000, 10000, 100000] {
        let spec = experiment(cents as f64 / 100., n);
        let mut run = spec.prepare().unwrap();
        let region = Region::new(ALLOCATOR);
        let start = Instant::now();

        run.advance(n / 2, &stopped).unwrap();

        let mut replay = run;

        run.advance(n, &stopped).unwrap();

        let report = run.finish().unwrap();
        let elapsed = start.elapsed();
        let stats = region.change();

        assert_eq!(stats.allocations, 0);
        replay.advance(n, &stopped).unwrap();

        let second = replay.finish().unwrap();

        assert_eq!(second.difference.mean.to_bits(), report.difference.mean.to_bits());
        std::hint::black_box(&snapshot);

        println!(
            "pairs={n} elapsed={elapsed:?} allocations={} checkpoint={} mean_delta={}",
            stats.allocations,
            std::mem::size_of_val(&run),
            report.difference.mean
        );
    }
}
