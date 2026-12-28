//! Exercise the public study boundary in one process with retained query results.
use millrace_data::Time;
use millrace_frontend::Workspace;
use millrace_host::empirical::Training;
use millrace_source::{SourceRevision, SourceSnapshot};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::alloc::System;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn measure<T>(n: u64, label: &str, f: impl FnOnce() -> T) -> T {
    let region = Region::new(ALLOCATOR);
    let start = Instant::now();
    let result = std::hint::black_box(f());
    let ns = start.elapsed().as_nanos();
    let stats = region.change();

    println!(
        "{label},{n},{ns},{},{},{},{}",
        stats.allocations,
        stats.reallocations,
        stats.bytes_allocated,
        stats.bytes_allocated as i64 - stats.bytes_deallocated as i64
    );

    result
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/north");

    println!("phase,iteration,ns,allocations,reallocations,allocated_bytes,retained_delta");

    let workspace = measure(0, "load", || {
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
            let text = SourceSnapshot::new(SourceRevision { file: i as u32 + 1, revision: 0 }, *file, src).unwrap();

            w = w.update(text).unwrap();
        }

        w
    });

    let study = |w: &Workspace| w.study("north", "Valuation", &|| false).unwrap().unwrap().unwrap();
    let job = measure(0, "cold", || study(&workspace));

    for i in 1..=16 {
        let cached = measure(i, "warm", || study(&workspace));

        assert!(Arc::ptr_eq(&cached, &job));
    }

    let (next, edited) = measure(0, "edit", || {
        let src = std::fs::read_to_string(root.join("north.mr")).unwrap();

        let text =
            SourceSnapshot::new(SourceRevision { file: 1, revision: 1 }, "north.mr", format!("{src}\n")).unwrap();

        let next = workspace.update(text).unwrap();
        let changed = study(&next);

        (next, changed)
    });

    let at = Time::new(1036800, 0);

    for (i, (current, program)) in [(&workspace, &job), (&next, &edited)].into_iter().enumerate() {
        let i = i as u64;
        let open = |sample, name| Training::open(&root, &program.study, sample, name, at, &|| false).unwrap();
        let history = measure(i, "closes", || open("forecast", "history"));
        let series = measure(i, "select", || history.series("price", &|| false).unwrap());
        let fit = measure(i, "fit", || series.log_returns().unwrap());

        assert_eq!(fit.result.fit.increments + 1, series.points().len());
        assert!(fit.result.fit.volatility > 0.);

        let chain = measure(i, "chain", || open("surface", "chain"));

        let result = measure(i, "calibrate", || {
            chain.calibrate(current, "north", "terms", &|| false).unwrap()
        });

        let params = &result.comparison.models[1].best().unwrap().parameters;

        assert!((params[0] - 0.18).abs() < 0.001 && (params[1] - 0.52).abs() < 0.001);

        let small = measure(i, "price_1024", || result.simulate(1024, 42, &|| false).unwrap());

        assert_eq!(small.len(), 4);
        drop(small);

        let pairs = measure(i, "price", || result.simulate(8192, 42, &|| false).unwrap());

        assert_eq!(pairs.len(), 4);
        measure(i, "drop", || drop((pairs, result, chain, fit, series, history)));
    }

    measure(0, "release", || drop((workspace, next, job, edited)));
}
