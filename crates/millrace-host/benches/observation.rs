//! Same command schedule, audit policy and evidence with three reader behaviours.
#[path = "../tests/support/client.rs"]
mod support;

use serde_json::{Value, json};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::alloc::System;
use std::time::Instant;
use support::{Client, build};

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

fn run(n: u64, mode: &str) -> Value {
    let mut client = Client::open();
    let command = build(n);

    measure(n, "build", || client.send(command).unwrap());

    let mut ask = |c| client.send(c).unwrap();
    let target = ask(json!({"op":"start","revision":1}))["target"].take();
    let snapshot = json!({"op":"snapshot","target":target});

    let mut cursor = if mode == "alone" {
        Value::Null
    } else {
        ask(snapshot.clone())["cursor"].take()
    };

    let version = measure(n, mode, || {
        let mut version = 0;
        let mut seen = 0;

        loop {
            let action = if version == 0 {
                json!({"kind":"resume","quantum":128,"through":n})
            } else {
                json!({"kind":"continue","quantum":128})
            };

            let status = ask(json!({"op":"control","target":target,"version":version,"action":action}));

            assert!(status["diagnostics"].is_null());
            version += 1;

            if mode == "live" {
                let mut update = ask(json!({"op":"changes","target":target,"cursor":cursor}));

                seen += update["records"].as_array().unwrap().len();
                cursor = update["cursor"].take();
                std::hint::black_box(serde_json::to_vec(&update).unwrap());
            }

            if status["running"].is_null() {
                assert_eq!(status["records"], n * 2);

                if mode == "live" {
                    assert_eq!(seen, n as usize * 2);
                }

                break version;
            }
        }
    });

    if mode == "stalled" {
        measure(n, "recover", || {
            let error = client
                .send(json!({"op":"changes","target":target,"cursor":cursor}))
                .unwrap_err();

            assert_eq!(error["code"], "gap");

            let view = client.send(snapshot).unwrap();

            assert_eq!(view["state"]["records"], n * 2);
        });
    }

    client
        .send(json!({"op":"checkpoint","target":target,"version":version}))
        .unwrap()
}

fn main() {
    for n in [1024, 8192, 32768] {
        let expected = run(n, "alone");

        for mode in ["stalled", "live"] {
            assert_eq!(expected, run(n, mode));
        }
    }
}
