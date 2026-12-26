//! Allocation accounting, separate from the uninstrumented end-to-end CLI benchmark.
use millrace::{
    dynamics::{Progress, Retention, Run},
    results,
};
use millrace_export::{Encoding, Publication, Selection};
use millrace_frontend::{Workspace, dynamics::Job};
use millrace_source::{SourceRevision, SourceSnapshot};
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
    let doc = SourceSnapshot::new(
        SourceRevision { file: 1, revision: 0 },
        "circulation.mr",
        include_str!("../../../examples/dynamics/circulation.mr"),
    )
    .unwrap();

    let site = doc.span(0..6).unwrap();
    let w = Workspace::standard().update(doc).unwrap();
    let mut job: Job = serde_json::from_str(include_str!("../../../examples/dynamics/circulation.json")).unwrap();

    job.scenario.retention = Retention::Required { archive: vec![], trace: false };

    let (sim, compile) = measure(|| w.simulation("circulation", job, site).unwrap());

    let scales = w.unit_scales(&sim.units);

    println!("microseconds, allocations, reallocations, allocated bytes");
    println!("compile {compile:?}");

    for days in [3650u64, 36500] {
        let horizon = days * 86400 - 1;
        let mut baseline = None;

        for mode in ["none", "parquet", "csv"] {
            for trial in 0..4 {
                let dir = tempfile::tempdir().unwrap();

                let ((mut vm, mut publication, mut capture, mut run), setup) = measure(|| {
                    let vm = sim.prepare().unwrap();

                    let enc: Option<Box<dyn Encoding>> = match mode {
                        "parquet" => Some(Box::new(millrace_export_parquet::Parquet)),
                        "csv" => Some(Box::new(millrace_export_csv::Csv)),
                        _ => None,
                    };

                    let p = enc.map(|e| {
                        Publication::create(
                            &dir.path().join("data"),
                            e,
                            results::schemas(),
                            &Selection {
                                tables: results::defaults(&sim.plan),
                                ..Selection::default()
                            },
                        )
                        .unwrap()
                    });

                    let mut capture = p.as_ref().map(|p| results::capture(&p.data));

                    let run = if let Some(c) = &mut capture {
                        Run::new_with_commit(&sim.plan, c)
                    } else {
                        Run::new(&sim.plan)
                    }
                    .unwrap();

                    (vm, p, capture, run)
                });

                let (_, steps) = measure(|| {
                    if let (Some(p), Some(c)) = (&mut publication, &mut capture) {
                        loop {
                            results::committed(&mut p.data, &run, c).unwrap();

                            if run.step_into(horizon, &mut vm, c).unwrap() == Progress::Complete {
                                break;
                            }
                        }
                    } else {
                        while run.step(horizon, &mut vm).unwrap() != Progress::Complete {}
                    }
                });

                let (_, finish) = measure(|| {
                    if let Some(mut p) = publication {
                        results::snapshot(&mut p.data, &run, &sim.units, &scales, &sim.account_paths).unwrap();
                        p.finish("simulate", "completed", serde_json::json!({})).unwrap();
                    }
                });

                let bytes = run.checkpoint().unwrap();

                assert_eq!(&bytes, baseline.get_or_insert_with(|| bytes.clone()));

                if trial != 0 {
                    println!("{days} {mode} {setup:?} {steps:?} {finish:?}");
                }
            }
        }
    }
}
