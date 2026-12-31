//! Admission, a full book sweep, failed publication, replay and clearing.
#[path = "../examples/markets/scenario.rs"]
mod scenario;

#[path = "market/retention.rs"]
mod retention;

#[path = "market/lifetimes.rs"]
mod lifetimes;

use millrace::dynamics::{Fault, Progress, Run, ScenarioIr, compile_scenario};
use millrace::market::MarketOpIr;
use scenario::{exchange, instruction, order, system};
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

fn workload(n: u64) -> ScenarioIr {
    let mut s = exchange();

    s.work_limit = n * 4;
    s.accounts[0].opening = n as i64 * 200;
    s.market.positions[1].opening = n as i64;
    s.market.venues[0].sessions = vec![(0, n + 2)];
    s.market.tickets.truncate(2);
    s.market.tickets.resize(n as usize + 1, s.market.tickets[1]);

    for i in 1..=n {
        s.market.tickets[i as usize].key = i;
        instruction(&mut s, i, 1, order(i as usize, 0, 1, 100 + (i * 37 % 31) as i64));
    }

    instruction(&mut s, n + 1, 0, order(0, 0, n as i64, 130));

    s
}

fn main() {
    println!("phase,n,ns,allocations,reallocations,requested,retained");

    lifetimes::measure_lifetimes();
    retention::measure_history();

    let mut s = exchange();

    s.market.problems.push(system());
    instruction(&mut s, 0, 3, MarketOpIr::Solve { problem: 0 });

    let p = compile_scenario(s).unwrap();
    let mut run = Run::new(&p).unwrap();
    let veto = |_| Err(Fault::Late);

    assert_eq!(run.try_step(0, &mut (), veto).unwrap_err().fault, Fault::Late);

    measure("solve_veto", 10000, || {
        for _ in 0..10000 {
            assert_eq!(run.try_step(0, &mut (), veto).unwrap_err().fault, Fault::Late);
        }
    });

    run.advance(0, &mut ()).unwrap();
    assert_eq!(run.market().solution(0).unwrap(), [97, 6]);

    for n in [256, 4096, 16384] {
        let authored = workload(n);
        let all = Region::new(ALLOCATOR);
        let plan = measure("compile", n, || compile_scenario(authored.clone()).unwrap());
        let mut r = measure("prepare", n, || Run::new(&plan).unwrap());

        measure("first", n, || r.advance(1, &mut ()).unwrap());
        measure("admit", n, || r.advance(n, &mut ()).unwrap());
        assert_eq!(r.step(n + 1, &mut ()).unwrap(), Progress::Prefix(n + 1));

        measure("veto_cold", n, || {
            assert_eq!(r.try_step(n + 1, &mut (), veto).unwrap_err().fault, Fault::Late)
        });

        measure("veto_warm", n, || {
            assert_eq!(r.try_step(n + 1, &mut (), veto).unwrap_err().fault, Fault::Late)
        });

        assert!(r.market().trades.is_empty());
        measure("sweep", n, || r.advance(n + 1, &mut ()).unwrap());
        assert_eq!(r.market().trades.len(), n as usize);

        assert!(
            r.market()
                .trades
                .windows(2)
                .all(|w| w[0].price <= w[1].price && (w[0].price != w[1].price || w[0].sell < w[1].sell))
        );

        let bytes = measure("save", n, || r.checkpoint().unwrap());
        let mut replay = measure("restore", n, || Run::restore(&plan, &bytes).unwrap());

        measure("clear", n, || r.advance(n + 3, &mut ()).unwrap());
        replay.advance(n + 3, &mut ()).unwrap();
        assert_eq!(r.checkpoint().unwrap(), replay.checkpoint().unwrap());
        assert_eq!(r.balances()[3], n as i64);
        println!("size,{n},0,0,0,{},0", bytes.len());
        measure("drop", n, || drop((r, replay, bytes)));
        drop(plan);

        let total = all.change();

        assert_eq!(total.bytes_allocated, total.bytes_deallocated);
    }
}
