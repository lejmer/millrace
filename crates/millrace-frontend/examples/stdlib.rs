//! Measure cold and repeated fresh workspaces. No CLI, file I/O or dataset writes.
use millrace_frontend::Workspace;
use millrace_source::{SourceRevision, SourceSnapshot};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::{alloc::System, time::Instant};

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn check(text: &str) {
    let source = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "sample.mr", text).unwrap();

    let w = Workspace::default()
        .update(source)
        .unwrap()
        .with_standard_library(u64::MAX)
        .unwrap();

    for (id, _) in w.files() {
        let report = w.diagnostics(id, &|| false).unwrap();

        assert!(!report.has_errors(), "{report:?}");
    }
}

fn main() {
    for (name, text) in [
        ("empty", "module sample;"),
        (
            "one",
            "module example; using std.probability.bernoulli; const ok: bool = bernoulli(p = 0.75, u = 0.5);",
        ),
        (
            "units",
            "module sample; dim Duration; unit Year: Duration; qty Rate = real[Year ^ -1];
             const dt: real[Year] = 0.25; const rate: Rate = 0.2; const step: real = rate * dt;",
        ),
        ("traders", include_str!("../../../docs/language/examples/samplers.mr")),
        ("diffusion", include_str!("../../../docs/language/examples/diffusion.mr")),
    ] {
        for count in [1, 100, 1000] {
            let region = Region::new(GLOBAL);
            let start = Instant::now();

            for _ in 0..count {
                check(text);
            }

            let micros = start.elapsed().as_micros();
            let s = region.change();

            println!(
                "{name} {count} {micros} {} {} {}",
                s.allocations, s.reallocations, s.bytes_allocated
            );
        }
    }
}
