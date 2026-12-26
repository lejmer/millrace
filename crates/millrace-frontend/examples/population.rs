//! Compare shared layouts with one scalar calculation per semantic key.
use millrace::dynamics::{Retention, Run, Value};
use millrace_frontend::{Workspace, dynamics::Job};
use millrace_source::{SourceRevision, SourceSnapshot};
use millrace_stochastic::{Address, Stream};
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

fn address(a: &str, b: &str) -> u64 {
    let digest = Sha256::digest(format!("{a}\0{b}"));

    u64::from_le_bytes(digest[..8].try_into().unwrap())
}

fn main() {
    println!("members phase [us, allocations, reallocations, allocated bytes]");

    for count in [0, 1, 1_000, 10_000, 100_000] {
        let text = include_str!("../../../docs/language/examples/population.mr")
            .replace("count 12", &format!("count {count}"));

        let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "population.mr", text).unwrap();
        let site = doc.span(0..6).unwrap();
        let w = Workspace::standard().update(doc).unwrap();
        let mut job: Job = serde_json::from_str(include_str!("../../../examples/dynamics/population.json")).unwrap();

        job.scenario.retention = Retention::Required { archive: vec![], trace: false };

        let root = job.scenario.realisation;

        let (sim, compile) = measure(|| w.simulation("workforce", job, site).unwrap());

        let plan = &sim.plan;

        let ((mut run, mut vm), prepare) = measure(|| (Run::new(plan).unwrap(), sim.prepare().unwrap()));

        let ((), execute) = measure(|| run.advance(0, &mut vm).unwrap());

        let (image, save) = measure(|| run.checkpoint().unwrap());

        let (restored, restore) = measure(|| Run::restore(plan, &image).unwrap());

        assert_eq!(restored.checkpoint().unwrap(), image);
        assert_eq!(run.state().len(), 2 * count);

        let busy = Stream::creation(root, address("workforce.Worker", ""), address("group", "demand"), true)
            .open(Address { occurrence: 0, purpose: 0 })
            < 0.75;

        let extra = Stream::creation(root, address("workforce.Worker", "workers"), address("site", "overtime"), false);

        for lane in 0..count {
            let overtime = if busy {
                extra.inclusive(lane as u64, 0, 4).unwrap()
            } else {
                0
            };

            for slot in [lane, lane + count] {
                assert_eq!(run.state()[slot], Value::Int(8 + overtime));
            }
        }

        println!(
            "{count} busy={busy} routes={} image={} compile {compile:?} prepare {prepare:?} execute {execute:?} save {save:?} restore {restore:?}",
            plan.routes.len(),
            image.len()
        );
    }
}
