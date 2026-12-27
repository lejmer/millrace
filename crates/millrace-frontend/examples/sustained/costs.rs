use super::{JOB, Json, MARKET, Program, SECTORS, SESSION, json};
use millrace::dynamics::{Commit, Progress, Run};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::{alloc::System, hint::black_box, time::Instant};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn measure<T>(phase: &str, f: impl FnOnce() -> T) -> T {
    let region = Region::new(ALLOCATOR);
    let start = Instant::now();
    let value = black_box(f());
    let us = start.elapsed().as_micros();
    let s = region.change();
    let net = s.bytes_allocated as i64 - s.bytes_deallocated as i64;

    println!("{phase},{us},{},{},{},{net}", s.allocations, s.reallocations, s.bytes_allocated);

    value
}

fn profile(module: &'static str, text: &str, job: Json, end: u64) {
    let root = std::env::temp_dir().join(format!(
        "millrace-costs-{}-{module}-{end}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));

    let (program, first) = measure("cold", || {
        let p = Program::new(module, text);
        let sim = p.compile(job.clone());

        (p, sim)
    });

    drop(first);

    let sim = measure("reuse", || program.compile(job));
    let grid = sim.series.as_ref().unwrap();
    let mut vm = measure("vm", || sim.prepare().unwrap());

    let (mut run, mut stream, mut batch) = measure("prepare", || {
        let mut r = Run::new(&sim.plan).unwrap();

        r.archive_trades(&root).unwrap();

        let stream = grid.stream(&r, false).unwrap();

        (r, stream, Commit::new(grid.envelopes()))
    });

    let requests = &grid.specification().requests;
    let mut sums = vec![0_i64; requests.len()];
    let mut rows = 0_u64;

    let mut advance = |to| {
        loop {
            let step = run.step_into(to, &mut vm, &mut batch).unwrap();

            stream
                .observe(&run, step, &batch, &mut |s| {
                    rows += 1;

                    if let Some(super::Value::Int(n)) = s.value {
                        sums[s.request] += n;
                    }

                    Ok::<_, ()>(())
                })
                .unwrap();

            if step == Progress::Complete {
                break;
            }
        }
    };

    if module == "session" {
        measure("opening", || advance(32400000000));
    }

    measure("advance", || advance(end));
    println!("sequence={},rows={rows}", run.sequence());

    for (r, n) in requests.iter().zip(sums) {
        if matches!(
            r.name.as_str(),
            "submissions" | "refused" | "opportunities" | "prints" | "rebalance" | "tactical"
        ) {
            println!("{}={n}", r.name);
        }
    }

    let bytes = measure("checkpoint", || stream.checkpoint(&run).unwrap());

    println!("image={}", bytes.len());
    measure("drop", || drop((run, vm, batch, stream)));

    let (restored, reader) = measure("restore", || {
        grid.restore(&bytes, |image| Run::restore_archived(&sim.plan, image, &root))
            .unwrap()
    });

    assert_eq!(reader.checkpoint(&restored).unwrap(), bytes);
    drop((restored, reader));
    std::fs::remove_dir_all(root).unwrap();
}

pub(super) fn run() {
    println!("phase,us,allocations,reallocations,bytes,net_bytes");

    for years in [1, 10, 100] {
        println!("years={years}");
        profile("sectors", SECTORS, serde_json::from_str(JOB).unwrap(), years * 365 * 86400 - 1);
    }

    for (count, rate, partial, participation) in [
        (1000, 0.000005, false, 0.85),
        (100000, 0.0, false, 0.85),
        (100000, 0.000005, true, 0.85),
        (100000, 0.000005, false, 0.85),
        (100000, 0.00001, false, 0.85),
        (100000, 0.000005, false, 0.5),
        (100000, 0.000005, false, 0.0),
    ] {
        let mut job: Json = serde_json::from_str(MARKET).unwrap();

        job["economy"]["parameters"] = json!({
            "clients.trade.activity":{"Real":rate},
            "clients.trade.partial":{"Bool":partial},
            "clients.trade.participation":{"Real":participation}
        });

        println!("count={count},rate={rate},partial={partial},participation={participation}");

        profile(
            "session",
            &SESSION.replace("count 100000", &format!("count {count}")),
            job,
            57601000000,
        );
    }
}

/// Compare the CLI's actual paired evaluator with and without decision evidence.
/// Keep process launch, display and JSON encoding out of the timed regions.
pub(super) fn comparisons() {
    use millrace_frontend::comparison::Experiment;

    let policy = include_str!("../../../../examples/dynamics/tight.json");

    println!("phase,us,allocations,reallocations,bytes,net_bytes");

    for days in [1, 365] {
        let mut reference = None;

        for explain in [false, true] {
            let end = days * 86400 - 1;

            for repetition in 0..4 {
                println!("days={days},explain={explain},repetition={repetition}");

                let p = measure("workspace", || Program::new("sectors", SECTORS));

                let mut experiment = measure("compile", || {
                    Experiment::new(
                        &p.workspace,
                        p.module,
                        p.site,
                        serde_json::from_str(JOB).unwrap(),
                        serde_json::from_str(policy).unwrap(),
                        Some(end),
                    )
                    .unwrap()
                });

                if explain {
                    experiment.explain_first();
                }

                measure("first", || experiment.next_pair().unwrap());

                measure("next-three", || {
                    for _ in 0..3 {
                        experiment.next_pair().unwrap();
                    }
                });

                let result = experiment.finish();
                let bytes = serde_json::to_vec(&result.metrics).unwrap();

                assert_eq!(&bytes, reference.get_or_insert_with(|| bytes.clone()));
            }
        }
    }
}
