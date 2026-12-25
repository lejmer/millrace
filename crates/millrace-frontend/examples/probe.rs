//! Same-process release controls. Net live allocator bytes exclude the input.
use millrace_base::Directory;
use millrace_parser::{parse, reparse};
use millrace_source::{Encoding, SourceRevision, SourceSnapshot};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::{alloc::System, collections::BTreeMap, hint::black_box, time::Instant};
#[global_allocator]
static GLOBAL: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;
fn sample<T>(name: &str, mut work: impl FnMut() -> T) {
    let mut times = [0; 21];
    let mut drops = [0; 21];
    let mut data = (0, 0, 0);
    for i in 0..21 {
        let region = Region::new(GLOBAL);
        let t = Instant::now();
        let value = black_box(work());
        times[i] = t.elapsed().as_nanos();
        let stats = region.change();
        data = (
            stats.allocations,
            stats.bytes_allocated,
            stats
                .bytes_allocated
                .saturating_sub(stats.bytes_deallocated),
        );
        let t = Instant::now();
        drop(value);
        drops[i] = t.elapsed().as_nanos();
    }
    times.sort_unstable();
    drops.sort_unstable();
    println!(
        "{name} {} {} {} {} {} {} {}",
        times[0], times[10], times[19], drops[10], data.0, data.1, data.2
    );
}
fn doc(text: &str, r: u32) -> SourceSnapshot {
    SourceSnapshot::new(
        SourceRevision {
            file: 0,
            revision: r,
        },
        "probe",
        text,
    )
    .unwrap()
}
fn main() {
    println!("case min_ns median_ns p95_ns drop_ns alloc bytes live");
    for n in [100u32, 10000] {
        let mut files = Directory::default();
        let mut full = BTreeMap::new();
        for i in 0..n {
            files.insert(i, i);
            full.insert(i, i);
        }
        let vec: Vec<_> = (0..n).collect();
        sample("page", || {
            let mut updated = files.clone();
            updated.insert(n / 2, 4);
            updated
        });
        sample("full", || {
            let mut updated = full.clone();
            updated.insert(n / 2, 4);
            updated
        });
        sample("dense", || {
            let mut updated = vec.clone();
            updated[n as usize / 2] = 4;
            updated
        });
        let mut s = String::from("module m;\nconst x: int = 1;\n");
        for i in 0..n {
            use std::fmt::Write;
            writeln!(s, "const y{i}: int = x + 1;").unwrap()
        }
        let source = doc(&s, 1);
        let p = parse(source.clone(), &|| false).unwrap();
        let updated = doc(&s.replacen(" = 1;", " = 2;", 1), 2);
        let e = reparse(updated.clone(), Some(&p), &|| false).unwrap();
        let count: usize = p.tree.blocks().iter().map(|(_, b)| b.entries()).sum();
        println!(
            "{n} {} bytes, {count} entries, {} scanned, {} reused, {} rescanned",
            s.len(),
            p.stats.scanned,
            e.stats.reused,
            e.stats.scanned
        );
        sample("cold", || parse(updated.clone(), &|| false).unwrap());
        sample("edit", || {
            reparse(updated.clone(), Some(&p), &|| false).unwrap()
        });
        sample("lookup", || p.tree.token_at(black_box(s.len() / 2)));
        sample("first", || {
            let x = doc(&s, 2);
            black_box(x.position(s.len(), Encoding::Utf16));
            x
        });
        sample("cached", || source.position(s.len(), Encoding::Utf16));
        let bad = doc(&s.replace("+ 1;", "+ ;"), 3);
        sample("broken", || parse(bad.clone(), &|| false).unwrap());
    }
    let mut w = millrace_frontend::Workspace::default()
        .update(doc(
            include_str!("../../../docs/language/examples/rebalancing.mr"),
            2,
        ))
        .unwrap();

    w = w
        .update(
            SourceSnapshot::new(
                SourceRevision {
                    file: 1,
                    revision: 0,
                },
                "finance",
                include_str!("../../../docs/language/examples/finance.mr"),
            )
            .unwrap(),
        )
        .unwrap();
    let index = w.index(&|| false).unwrap();
    sample("bind-fund", || {
        millrace_frontend::bind_model(&index, "research.rebalancing", "RebalancingFund").unwrap()
    });
    sample("cached-fund", || {
        w.model("research.rebalancing", "RebalancingFund", &|| false)
            .unwrap()
            .unwrap()
    });
    let vm = millrace::BytecodeBackend {
        instruction_limit: 1_000_000,
    };
    for name in [
        "FirstBuyLot",
        "SufficientConditions",
        "LotSizeEffect",
        "LargerLotsReduceDemand",
    ] {
        let b = w
            .study("research.rebalancing", name, &|| false)
            .unwrap()
            .unwrap()
            .unwrap();
        sample(name, || {
            millrace::study::run(b.model(), &b.study, &vm, Default::default()).unwrap()
        });
    }
    let deep = doc(
        &format!(
            "module m; const x: int = {}0{};",
            "(".repeat(55),
            ")".repeat(55)
        ),
        0,
    );
    sample("deep", || parse(deep.clone(), &|| false).unwrap());
}
