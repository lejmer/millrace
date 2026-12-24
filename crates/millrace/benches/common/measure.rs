use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::alloc::System;
use std::hint::black_box;
use std::time::Instant;

#[global_allocator]
pub static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

pub fn measure<T>(label: &str, hot: bool, mut work: impl FnMut() -> T) -> T {
    let region = Region::new(ALLOCATOR);
    let start = Instant::now();
    let result = black_box(work());
    let first = start.elapsed().as_nanos();
    let stats = region.change();
    let mut samples = [0; 1000];
    for ns in &mut samples {
        let start = Instant::now();
        black_box(work());
        *ns = start.elapsed().as_nanos();
    }
    let total = region.change();
    if hot {
        assert_eq!(
            (total.allocations, total.reallocations, total.deallocations),
            (0, 0, 0)
        );
    }
    samples.sort_unstable();
    println!(
        "{label} first={first} p50={} p95={} p99={} max={} alloc={} grow={} requested={} retained={}",
        samples[499],
        samples[949],
        samples[989],
        samples[999],
        stats.allocations,
        stats.reallocations,
        stats.bytes_allocated,
        stats.bytes_allocated - stats.bytes_deallocated
    );
    result
}
