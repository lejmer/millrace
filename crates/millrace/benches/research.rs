//! One necessary support containing every candidate and one empirical threshold.
use millrace::inference::{
    Content, Context, Partition, Register, Rule, Search,
    discovery::{Discovery, Threshold},
    empirical::{Dataset, Missing, Observation},
};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::alloc::System;
use std::hint::black_box;
use std::time::Instant;

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn measure<T>(phase: &str, n: u32, f: impl FnOnce() -> T) -> T {
    let region = Region::new(ALLOCATOR);
    let start = Instant::now();
    let result = black_box(f());
    let ns = start.elapsed().as_nanos();
    let stats = region.change();
    let net = stats.bytes_allocated as i64 - stats.bytes_deallocated as i64;

    println!(
        "{phase},{n},{ns},{},{},{},{net}",
        stats.allocations, stats.reallocations, stats.bytes_allocated
    );

    result
}

fn proof(n: u32) {
    let all = Region::new(ALLOCATOR);

    let mut s = measure("partition", n, || {
        let mut t = Partition::new(n as usize);

        for i in 0..=n {
            t.push(i == n, |j| Ok::<_, ()>(i as usize != j)).unwrap();
        }

        Search::new(t)
    });

    let mut proof = None;

    measure("search", n, || {
        while !s.complete() {
            s.advance(16, &|| false, |p| assert!(proof.replace(p).is_none()));
        }
    });

    assert_eq!(s.visited, n as usize + 1);

    let p = proof.unwrap();

    measure("verify", n, || assert!(p.verify(s.table())));
    drop((s, p));

    let stats = all.change();

    assert_eq!(stats.bytes_allocated, stats.bytes_deallocated);
}

fn discovery(n: u32) {
    let all = Region::new(ALLOCATOR);
    let cut = i64::from(n / 2);

    let mut s = measure("generate", n, || {
        let points = (0..i64::from(n)).map(|i| (i, i >= cut)).collect();
        let mut d = Discovery::new(points, 2 * n as usize).unwrap();

        d.advance(n as usize * 2, &|| false).unwrap();

        d
    });

    assert!(s.complete());

    let ranked = measure("rank", n, || s.ranked());
    let rule = Threshold { cut, high: true };

    assert_eq!(ranked[0].mechanism, rule);

    measure("duplicates", n, || {
        for _ in 0..10000 {
            s.hint(rule).unwrap();
        }
    });

    assert_eq!(s.duplicates(), 10000);
    drop((s, ranked));

    let domain: Vec<_> = (0..i64::from(n)).collect();

    let series = |label: bool| {
        (0..u64::from(n))
            .rev()
            .map(|i| {
                let event = 2 * i + u64::from(label);

                let value = if label {
                    i64::from(i as i64 >= cut)
                } else {
                    i as i64
                };

                Observation {
                    event,
                    available: event,
                    revision: 1,
                    value: Some(value),
                }
            })
            .collect()
    };

    let mut data = Dataset {
        adapter: 1,
        independent_holdout: true,
        vintage: "v".into(),
        population: "p".into(),
        unit: "int".into(),
        predictor: "x".into(),
        outcome: "y".into(),
        horizon: 1,
        split: n as u64,
        as_of: 2 * u64::from(n),
        missing: Missing::Reject,
        decisions: (0..u64::from(n)).map(|v| 2 * v).collect(),
        features: series(false),
        labels: series(true),
    };

    let score = measure("score", n, || data.evaluate(rule, &domain, n as usize * 2, 0.05).unwrap());

    assert_eq!(score.misses, 0);
    assert_eq!(score.null_misses, n as usize / 2);
    data.features[0].available += 1;

    measure("leak", n, || {
        assert!(data.evaluate(rule, &domain, n as usize * 2, 0.05).is_err())
    });

    drop((data, score, domain));

    let stats = all.change();

    assert_eq!(stats.bytes_allocated, stats.bytes_deallocated);
}

fn history(n: u32) {
    let first = Rule {
        id: "default".into(),
        revision: 1,
        target: "lot".into(),
        category: "rule".into(),
        statement: "lot".into(),
        unit: "shares".into(),
        rationale: "venue".into(),
        origin: "source".into(),
        value: Content::Integer(1),
        start: 0,
        end: 100,
        available: 0,
        entity: None,
        information: None,
        private_to: None,
        priority: 0,
        overrides: vec![],
        alternatives: vec![1, 2, 3],
        calibration: None,
        evidence: vec![],
        dependencies: vec![],
        trust: Default::default(),
    };

    let rows = (0..n)
        .map(|i| Rule {
            revision: u64::from(i),
            available: u64::from(i),
            ..first.clone()
        })
        .collect();

    let register = measure("history", n, || Register::build(rows).unwrap());

    measure("lookups", n, || {
        for i in 0..1024 {
            let known = (i * 37) % u64::from(n);

            let ctx = Context {
                entity: 0,
                information: 0,
                observer: 0,
                known,
                effective: 1,
            };

            assert_eq!(register.resolve("lot", black_box(ctx)).unwrap().revision, known);
        }
    });
}

#[allow(dead_code)]
#[path = "../examples/economy/scenario.rs"]
mod economy;

fn plans(n: u32) {
    use millrace::inference::interventions::{Arm, Edit, Prepared};
    use millrace::network::Measure;

    let s = economy::economy(400, economy::detailed());

    let arms = (0..n)
        .map(|i| Arm {
            name: i.to_string(),
            edits: vec![Edit::Respond {
                after: 4,
                policy: 2,
                response: economy::stochastic(),
            }],
            holds: vec![],
            coupled: vec![],
            independent_group: None,
        })
        .collect();

    let prepared = measure("arms", n, || {
        Prepared::compile(s, arms, vec![4, 7, 11], vec![Measure::SettledVolume(0)]).unwrap()
    });

    assert_eq!(prepared.distinct_plans(), 2);

    let mut count = 0;

    measure("compare", n, || {
        prepared
            .evaluate(
                &[],
                |_| (),
                |c| {
                    assert_eq!(c.baseline[2], 6);
                    assert!(matches!(c.treatment[2], 1..=2));
                    count += 1;
                },
            )
            .unwrap()
    });

    assert_eq!(count, n);
}

fn surface(n: u32) {
    use millrace::inference::{Axis, Grid, Type};

    let all = Region::new(ALLOCATOR);

    let grid = Grid::new(
        (0..2)
            .map(|id| Axis {
                input: millrace::InputId(id),
                ty: Type::number(millrace_symbols::Domain::Int),
                levels: (0..i64::from(n)).collect(),
            })
            .collect(),
        65536,
        1 << 27,
    )
    .unwrap();

    let mut search = measure("surface", n, || grid.search(|x| Ok::<_, ()>(x[0] > x[1])).unwrap());

    search.advance(1, &|| false, |_| panic!());

    let bytes = measure("save", n, || search.checkpoint([9; 32]));
    let table = search.into_table();
    let restored = measure("restore", n, || Search::restore(table, [9; 32], &bytes).unwrap());

    assert_eq!(restored.visited, 1);
    drop((restored, bytes, grid));

    let stats = all.change();

    assert_eq!(stats.bytes_allocated, stats.bytes_deallocated);
}

fn main() {
    println!("phase,n,ns,allocations,reallocations,requested,net");

    for n in [1, 8, 32, 128] {
        plans(n);
    }

    for n in [16, 256, 2048, 8192] {
        history(n);
    }

    for n in [8, 32, 128, 512] {
        proof(n)
    }

    for n in [8, 32, 128] {
        surface(n);
    }

    for n in [32, 256, 4096, 65536] {
        discovery(n)
    }
}
