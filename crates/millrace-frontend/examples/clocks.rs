//! Compare shared layouts with one scalar calculation per semantic key.
use millrace::dynamics::{Commit, Progress, Retention, Run, Value};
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

// The same pinned workload must produce the same ordered envelopes, including marks.
fn main() {
    println!(
        "members end scalar cursors deliveries checkpoint_bytes [us, allocations, reallocations, allocated bytes]"
    );

    for (count, end) in [
        (1, 5000),
        (1000, 5000),
        (10000, 5000),
        (1000, 50000),
        (100000, 100),
    ] {
        let text =
            include_str!("../../../docs/language/examples/arrivals.mr").replace("count 4", &format!("count {count}"));

        let doc = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "arrivals.mr", text).unwrap();
        let site = doc.span(0..6).unwrap();
        let w = Workspace::standard().update(doc).unwrap();
        let mut reference = None;

        for scalar in [false, true] {
            let mut job: Job = serde_json::from_str(include_str!("../../../examples/dynamics/arrivals.json")).unwrap();

            job.scenario.retention = Retention::Required { archive: vec![], trace: false };
            job.economy.as_mut().unwrap().clocks.scalar = scalar;

            let (sim, compile) = measure(|| w.simulation("arrivals", job, site).unwrap());

            let mut vm = sim.prepare().unwrap();
            let mut run = Run::new(&sim.plan).unwrap();
            let mut out = Commit::new(true);
            let mut digest = Sha256::new();
            let mut deliveries = 0;

            let (_, execute) = measure(|| {
                while run.step_into(end, &mut vm, &mut out).unwrap() != Progress::Complete {
                    for d in out.deliveries() {
                        deliveries += 1;
                        digest.update(d.id.to_le_bytes());
                        digest.update(d.occurrence.to_le_bytes());
                        digest.update(d.at.tick.to_le_bytes());
                        digest.update(d.at.batch.to_le_bytes());
                        digest.update(d.route.to_le_bytes());

                        if let Some(Value::Int(lots)) = d.fields.get(0) {
                            digest.update(lots.to_le_bytes());
                        }
                    }
                }
            });

            let hash = digest.finalize();

            assert_eq!(reference.get_or_insert(hash), &hash);

            let bytes = run.checkpoint().unwrap().len();
            let cursors = sim.plan.clocks.as_ref().unwrap().count;

            println!("{count} {end} {scalar} {cursors} {deliveries} {bytes} compile {compile:?} run {execute:?}");
        }
    }
}
