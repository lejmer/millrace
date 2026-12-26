//! Measure user-defined transforms with and without shared clock cursors.
use millrace::dynamics::{Retention, Run, Value};
use millrace_frontend::{Workspace, dynamics::Job};
use millrace_source::{SourceRevision, SourceSnapshot};
use sha2::{Digest, Sha256};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::{alloc::System, time::Instant};

#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn measure<T>(f: impl FnOnce() -> T) -> (T, [usize; 4]) {
    let region = Region::new(GLOBAL);
    let start = Instant::now();
    let result = f();
    let us = start.elapsed().as_micros() as usize;
    let s = region.change();

    (result, [us, s.allocations, s.reallocations, s.bytes_allocated])
}

fn main() {
    println!("members scalar [us, allocations, reallocations, allocated bytes] checkpoint_bytes");

    for count in [1, 1000, 10000, 100000] {
        let text =
            include_str!("../../../docs/language/examples/samplers.mr").replace("count 4", &format!("count {count}"));

        let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "samplers.mr", text).unwrap();
        let site = doc.span(0..6).unwrap();
        let mut reference = None;

        for scalar in [false, true] {
            let mut job: Job = serde_json::from_str(include_str!("../../../examples/dynamics/arrivals.json")).unwrap();

            job.scenario.retention = Retention::Required { archive: vec![], trace: false };
            job.economy.as_mut().unwrap().clocks.scalar = scalar;

            let (sim, build) = measure(|| {
                Workspace::standard()
                    .update(doc.clone())
                    .unwrap()
                    .simulation("samplers", job, site)
                    .unwrap()
            });

            let ((mut vm, mut run), start) = measure(|| {
                let mut vm = sim.prepare().unwrap();
                let mut run = Run::new(&sim.plan).unwrap();

                run.advance(0, &mut vm).unwrap();

                (vm, run)
            });

            let mut hash = Sha256::new();

            let (_, steady) = measure(|| {
                for tick in 1..=5 {
                    run.advance(tick * 1000, &mut vm).unwrap();

                    for state in run.state() {
                        match state {
                            Value::Int(v) => hash.update(v.to_le_bytes()),
                            Value::Real(v) => hash.update(v.to_le_bytes()),
                            _ => unreachable!(),
                        }
                    }
                }
            });

            let digest = hash.finalize();

            assert_eq!(reference.get_or_insert(digest), &digest);

            let image = run.checkpoint().unwrap();
            let mut resumed = Run::restore(&sim.plan, &image).unwrap();

            resumed.advance(6000, &mut vm).unwrap();
            run.advance(6000, &mut vm).unwrap();
            assert_eq!(resumed.state(), run.state());
            println!("{count} {scalar} {build:?} {start:?} {steady:?} {}", image.len());
        }
    }
}
