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

    let mut buffer = Vec::new();
    let target = client.send(json!({"op":"start","revision":1})).unwrap()["target"].take();
    let snapshot = json!({"op":"snapshot","target":target});

    let mut cursor = if mode == "alone" {
        Value::Null
    } else {
        client.send(snapshot.clone()).unwrap()["cursor"].take()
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

            let status = client
                .send(json!({"op":"control","target":target,"version":version,"action":action}))
                .unwrap();

            assert!(status["diagnostics"].is_null());
            version += 1;

            if mode == "direct" || mode == "live" {
                let command = json!({"op":"changes","target":target,"cursor":cursor});

                if mode == "direct" {
                    client.wire(command, &mut buffer);
                } else {
                    let reply = client.send(command).unwrap();

                    buffer.clear();
                    buffer.extend_from_slice(br#"{"v":1,"ok":"#);
                    serde_json::to_writer(&mut buffer, &reply).unwrap();
                    buffer.push(b'}');
                }

                let page: Response = serde_json::from_slice(&buffer).unwrap();

                seen += page.ok.records.len();
                cursor = Value::String(page.ok.cursor);
            }

            if status["running"].is_null() {
                assert_eq!(status["records"], n * 2);

                if mode == "live" || mode == "direct" {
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

#[derive(serde::Deserialize)]
struct Response<'a> {
    #[serde(borrow)]
    ok: Page<'a>,
}

#[derive(serde::Deserialize)]
struct Page<'a> {
    cursor: String,
    #[serde(borrow)]
    records: Vec<&'a serde_json::value::RawValue>,
}

fn sparse(n: u64) {
    let mut c = Client::open();

    c.send(support::population(n)).unwrap();

    let target = c.send(json!({"op":"start","revision":1})).unwrap()["target"].take();
    let grant = c.send(json!({"op":"grant","actor":n-1,"target":target})).unwrap();

    c.as_reader(grant);

    let mut poll = || {
        let answer = c.send(json!({"op":"snapshot","target":target})).unwrap();

        assert_eq!(answer["state"]["accounts"][0]["balance"], n - 1);
    };

    measure(n, "index", &mut poll);

    measure(n, "poll", || {
        for _ in 0..512 {
            poll();
        }
    });
}

fn study(n: u64, width: usize) {
    let mut c = Client::open();
    let outputs = (0..width).map(|i| format!("out y{i}: int=x; ")).collect::<String>();
    let records = (0..width).map(|i| format!("record m.y{i}; ")).collect::<String>();

    let text = format!(
        "module many; model M {{in x: int; {outputs}}} expt Run {{model m: M; domain m.x in 1..={n}; {records}}}"
    );

    c.send(json!({"op":"build","files":[{"uri":"many.mr","text":text}],"manifest":null,"base":0}))
        .unwrap();

    let read = json!({"op":"study","revision":1,"name":"Run","steps":1024,"offset":0});
    let compare = json!({"op":"compare_studies","left":1,"right":1,"name":"Run","steps":1024});

    c.send(read.clone()).unwrap();
    measure(n, &format!("study-page-{width}"), || c.send(read).unwrap());

    let result = measure(n, &format!("study-compare-{width}"), || c.send(compare).unwrap());

    assert_eq!(result["verdict"], "identical");
}

fn main() {
    if std::env::args().any(|arg| arg == "--studies") {
        for n in [1024, 32768] {
            for width in [1, 8] {
                study(n, width);
            }
        }

        return;
    }

    for n in [1024, 8192, 32768] {
        sparse(n);

        let expected = run(n, "alone");

        for mode in ["stalled", "live", "direct"] {
            assert_eq!(expected, run(n, mode));
        }
    }
}
