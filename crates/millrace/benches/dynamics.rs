//! One launch prints one measured sample per phase. Run several launches.
#[path = "../examples/dynamics/scenario.rs"]
mod scenario;

use millrace::dynamics::{EffectIr, Fault, Progress, ReadIr, Run, ScenarioIr, compile_scenario};
use scenario::{DEADLINE, delivery, funding, route};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::alloc::System;
use std::hint::black_box;
use std::time::Instant;

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn measure<T>(phase: &str, n: u64, f: impl FnOnce() -> T) -> T {
    let region = Region::new(ALLOCATOR);
    let start = Instant::now();
    let result = black_box(f());
    let ns = start.elapsed().as_nanos();
    let stats = region.change();
    let live = stats.bytes_allocated as i64 - stats.bytes_deallocated as i64;

    println!(
        "{phase},{n},{ns},{},{},{},{live}",
        stats.allocations, stats.reallocations, stats.bytes_allocated
    );

    result
}

fn series(n: u64) -> ScenarioIr {
    ScenarioIr {
        actors: vec!["Venue".into()],
        revision: 1,
        ticks_per_second: 1,
        batch_limit: 16,
        work_limit: 4 * n,
        routes: vec![route(
            "Signal",
            0,
            0,
            vec![EffectIr::Record(ReadIr::Present(0)).into()],
        )],
        events: (0..n).map(|i| delivery(i, 0, i)).collect(),
        ..ScenarioIr::default()
    }
}

fn independent_rates(n: u64, common: bool) {
    use millrace::dynamics::{Dynamics, Integral, Method, Process};

    let processes = (0..n)
        .map(|key| Process {
            key,
            owner: 0,
            initial: 0.,
            dynamics: Dynamics::Affine { intercept: 1., slope: 0. },
            method: Method::Linear,
            integral: Integral::Pathwise,
            driver: None,
            tolerance: 1e-8,
            max_step: if common || key == 0 {
                1
            } else {
                1024
            },
            jumps: vec![],
            links: vec![],
            guard: None,
        })
        .collect();

    let s = ScenarioIr {
        actors: vec!["Lab".into()],
        ticks_per_second: 1024,
        batch_limit: 16,
        work_limit: 4096,
        processes,
        ..ScenarioIr::default()
    };

    let plan = compile_scenario(s).unwrap();
    let mut run = Run::new(&plan).unwrap();

    let phase = if common {
        "every_tick"
    } else {
        "multirate"
    };

    measure(phase, n, || run.advance(1024, &mut ()).unwrap());

    assert_eq!(
        run.evidence().coordinate_trials,
        if common {
            1024 * n
        } else {
            1023 + n
        }
    );

    for i in 0..n {
        assert_eq!(run.process(i as u32), Some(1.));
    }
}

fn main() {
    println!("phase,n,ns,allocations,reallocations,allocated,net");

    let warm = compile_scenario(series(128)).unwrap();

    Run::new(&warm).unwrap().advance(128, &mut ()).unwrap();

    for n in [16, 256, 4096] {
        independent_rates(n, false);
        independent_rates(n, true);
    }

    let plan = compile_scenario(funding(60, 1)).unwrap();
    let mut r = Run::new(&plan).unwrap();

    r.advance(DEADLINE - 121, &mut ()).unwrap();

    let reject = |_: Progress| Err(Fault::Cancellation);

    assert!(r.try_step(DEADLINE, &mut (), reject).is_err());

    measure("veto", 10000, || {
        for _ in 0..10000 {
            assert!(r.try_step(DEADLINE, &mut (), reject).is_err());
        }
    });

    r.advance(DEADLINE + 120, &mut ()).unwrap();
    assert_eq!(r.balances(), [3000, 15000, 6000]);

    for n in [1024, 16384, 65536] {
        let mut authored = series(n);
        let bounded = std::env::var_os("MILLRACE_BENCH_REQUIRED").is_some();

        if bounded {
            authored.retention = millrace::dynamics::Retention::Required { archive: vec![], trace: false };
        }

        let all = Region::new(ALLOCATOR);
        let plan = measure("compile_scenario", n, || compile_scenario(authored.clone()).unwrap());
        let mut r = measure("prepare", n, || Run::new(&plan).unwrap());

        measure("first", n, || r.advance(0, &mut ()).unwrap());
        measure("drain", n, || r.advance(n, &mut ()).unwrap());

        if bounded {
            assert!(r.trace().is_empty());
            assert_eq!(r.retained_deliveries(0), Some(2));
        } else {
            assert_eq!(r.trace().len() as u64, 2 * n);
        }

        let bytes = measure("save", n, || r.checkpoint().unwrap());
        let recovered = measure("restore", n, || Run::restore(&plan, &bytes).unwrap());

        assert_eq!(r.trace(), recovered.trace());
        println!("size,{n},0,0,0,{},0", bytes.len());
        measure("drop", n, || drop((r, recovered, bytes)));
        drop(plan);

        let total = all.change();

        assert_eq!(total.bytes_allocated, total.bytes_deallocated);
    }
}
