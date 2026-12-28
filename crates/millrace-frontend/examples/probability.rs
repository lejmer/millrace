//! Matched scalar pricing probe. Run in release mode, outside the test runner.
use std::alloc::System;
use std::hint::black_box;
use std::time::{Duration, Instant};

use millrace::estimators::{Design, Observation, Rule};
use millrace::{Data, Evaluator, specialize};
use millrace_frontend::Workspace;
use millrace_numerics::{Number, Rational};
use millrace_source::{SourceRevision, SourceSnapshot};
use millrace_symbols::dynamics::Realisation;
use millrace_vm::procedure::Image;
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const SOURCE: &str = include_str!("../../../examples/probability/sampling.mr");
const RUNS: usize = 7;

fn reference(u: f64, v: f64) -> f64 {
    (1.25 * u.sqrt() - v).max(0.0)
}

fn grid(side: usize) -> Vec<[f64; 2]> {
    let coordinate = |n: usize| (n as f64 + 0.5) / side as f64;

    // Odd stride permutes the power-of-two grid. Vary both inputs on
    // consecutive calls so invariant work isn't accidentally cached.
    (0..side * side)
        .map(|index| {
            let cell = index * 7919 % (side * side);

            [coordinate(cell / side), coordinate(cell % side)]
        })
        .collect()
}

fn measure(label: &str, points: &[[f64; 2]], mut price: impl FnMut(f64, f64) -> f64) {
    let mut expected = 0.0;

    for &[u, v] in points {
        let value = reference(u, v);

        assert_eq!(price(u, v).to_bits(), value.to_bits(), "{label} at {u}, {v}");
        expected += value;
    }

    let mut elapsed = [Duration::ZERO; RUNS];
    let region = Region::new(ALLOCATOR);

    for time in &mut elapsed {
        let mut sum = 0.0;
        let start = Instant::now();

        for &[u, v] in points {
            sum += black_box(price(black_box(u), black_box(v)));
        }

        *time = start.elapsed();
        assert_eq!(sum.to_bits(), expected.to_bits());
    }

    let stats = region.change();

    elapsed.sort_unstable();

    let per_point = |total: usize| total as f64 / (points.len() * RUNS) as f64;
    let ms = |time: Duration| time.as_secs_f64() * 1000.0;

    println!(
        "{label:20} {:6} points  {:8.3} ms [{:8.3}, {:8.3}]  {:5.2} alloc+realloc/pt  {:7.2} B allocated/pt",
        points.len(),
        ms(elapsed[RUNS / 2]),
        ms(elapsed[0]),
        ms(elapsed[RUNS - 1]),
        per_point(stats.allocations + stats.reallocations),
        per_point(stats.bytes_allocated),
    );
}

// Same lattice as std.numerics.Expectation with 64 points. Vary only the
// seed between estimates. Include randomization and uncertainty estimation.
fn estimate(seed: u64, price: &mut impl FnMut(&[f64]) -> f64) -> [u64; 2] {
    let design = Design {
        root: Realisation { seed, replicate: 0, group: 0 },
        key: 0,
    };

    let rule = Rule::Lattice { points: 64, generators: &[1, 39] };

    let result = design
        .estimate(256, rule, 0.0, &mut [0.0; 2], |x| Ok(Observation::plain(price(x))))
        .unwrap();

    assert_eq!(result.evaluations, 16_384);

    [
        result.estimate.mean.to_bits(),
        result.estimate.standard_error.to_bits(),
    ]
}

fn batch(label: &str, expected: &[[u64; 2]; 64], mut price: impl FnMut(&[f64]) -> f64) {
    let mut elapsed = [Duration::ZERO; RUNS];
    let region = Region::new(ALLOCATOR);

    for time in &mut elapsed {
        let start = Instant::now();

        for (seed, reference) in expected.iter().enumerate() {
            assert_eq!(estimate(seed as u64, &mut price), *reference);
        }

        *time = start.elapsed();
    }

    let stats = region.change();

    elapsed.sort_unstable();

    println!(
        "{label} 64 estimates {:?} [{:?}, {:?}], {} alloc+realloc across {RUNS} batches",
        elapsed[RUNS / 2],
        elapsed[0],
        elapsed[RUNS - 1],
        stats.allocations + stats.reallocations,
    );
}

fn finite_cases() {
    let mut workspace = Workspace::standard();
    let mut site = None;

    for (file, name, text) in [
        (1, "finite.mr", include_str!("../../../examples/probability/finite.mr")),
        (2, "study.mr", include_str!("../../../examples/probability/study.mr")),
    ] {
        let source = SourceSnapshot::new(SourceRevision { file, revision: 0 }, name, text).unwrap();

        site = Some(source.span(0..6).unwrap());
        workspace = workspace.update(source).unwrap();
    }

    let ratio = |n, d| Data::Num(Number::Ratio(Rational::new(n, d).unwrap()));

    for (name, expected) in [
        ("shared_variance", ratio(3, 4)),
        ("independent_variance", ratio(3, 8)),
        ("same_law", Data::Bool(true)),
        ("expected_peak", ratio(5, 16)),
    ] {
        let (plan, entry) = workspace.selected_function("study", name, site.unwrap(), &|| false).unwrap();

        let mut worker = Image::prepare(&plan, Default::default()).unwrap().worker();

        assert_eq!(worker.evaluate(entry, &[]).unwrap(), expected);

        let mut elapsed = [Duration::ZERO; RUNS];
        let region = Region::new(ALLOCATOR);

        for time in &mut elapsed {
            let start = Instant::now();

            for _ in 0..1000 {
                assert_eq!(worker.evaluate(entry, &[]).unwrap(), expected);
            }

            *time = start.elapsed();
        }

        let stats = region.change();

        elapsed.sort_unstable();

        println!(
            "{name} {:?}/call, {} alloc+realloc/call, {} B allocated/call",
            elapsed[RUNS / 2] / 1000,
            (stats.allocations + stats.reallocations) / (1000 * RUNS),
            stats.bytes_allocated / (1000 * RUNS),
        );
    }
}

fn main() {
    let start = Instant::now();
    let source = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "sampling.mr", SOURCE).unwrap();
    let site = source.span(0..6).unwrap();
    let workspace = Workspace::standard().update(source).unwrap();

    println!("Workspace setup {:?}", start.elapsed());

    let grids = [32, 128, 256].map(grid);

    for points in &grids {
        measure("native Rust", points, reference);
    }

    let mut native = |x: &[f64]| reference(x[0], x[1]);
    let expected = std::array::from_fn(|seed| estimate(seed as u64, &mut native));

    println!(
        "Seed 42 mean {}, standard error {}",
        f64::from_bits(expected[42][0]),
        f64::from_bits(expected[42][1])
    );

    batch("native Rust", &expected, native);

    for name in [
        "direct",
        "callback",
        "checked",
        "checked_callback",
        "wrapped",
        "reused",
    ] {
        let start = Instant::now();

        let (plan, entry) = workspace.selected_function("sampling", name, site, &|| false).unwrap();

        let selection = start.elapsed();

        let start = Instant::now();

        let fixed: Vec<_> = plan
            .routines
            .iter()
            .enumerate()
            .filter_map(|(id, f)| (f.name.as_ref() == "sampling.prepared").then_some(id))
            .collect();

        assert_eq!(fixed.len(), usize::from(name == "reused"));

        let mut worker = Image::prepare(&plan, Default::default())
            .unwrap()
            .precompute(&fixed)
            .unwrap()
            .worker();

        println!("{name} selection {selection:?}, VM setup {:?}", start.elapsed());

        for points in &grids {
            measure(&format!("VM {name}"), points, |u, v| {
                let args = [Data::Num(Number::Real(u)), Data::Num(Number::Real(v))];

                let Data::Num(Number::Real(result)) = worker.evaluate(entry, &args).unwrap() else {
                    panic!("expected real");
                };

                result
            });
        }

        let start = Instant::now();

        match specialize(&plan, entry) {
            Ok(kernel) => {
                let mut evaluator = Evaluator::new(&kernel);

                println!("{name} kernel setup {:?}, {} operations", start.elapsed(), kernel.nodes().len());

                if name.starts_with("checked") {
                    for u in [0.0, 1.0] {
                        assert!(evaluator.value(&[u, 0.5]).is_err());
                    }
                }

                batch(name, &expected, |x| evaluator.value(x).unwrap());

                for points in &grids {
                    measure(&format!("kernel {name}"), points, |u, v| evaluator.value(&[u, v]).unwrap());
                }
            }
            Err(error) => {
                assert!(matches!(name, "wrapped" | "reused"), "{error:?}");
                println!("{name} specialization rejected {error:?}");
            }
        }
    }

    finite_cases();
}
