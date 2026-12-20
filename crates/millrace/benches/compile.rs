//! Measure lowering and plan teardown separately from model construction.

use std::hint::black_box;
use std::time::Instant;

use millrace::{Currency, ExecutionPlan, InputId, Model, NumberDomain, QuantityType, RootId, Unit};

const WARMUP: usize = 10_000;
const ITERATIONS: usize = 500_000;
const REPETITIONS: usize = 7;

fn measure(label: &str, model: &Model) {
    let run = |count| {
        let start = Instant::now();
        for _ in 0..count {
            let _ = black_box(black_box(model).compile());
        }
        start.elapsed().as_secs_f64() * 1e9 / count as f64
    };
    run(WARMUP);
    let mut samples = [0.0; REPETITIONS];
    for sample in &mut samples {
        *sample = run(ITERATIONS);
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{label} ns/compile (min, median, max) {:.1}, {:.1}, {:.1}",
        samples[0],
        samples[REPETITIONS / 2],
        samples[REPETITIONS - 1]
    );
}

fn main() {
    let sek = QuantityType {
        domain: NumberDomain::Rational,
        unit: Unit::Money(Currency::SEK),
    };
    let eur = QuantityType {
        unit: Unit::Money(Currency::EUR),
        ..sek
    };
    let mut valid = Model::subtract(RootId(1), InputId(42), InputId(17));
    valid.bind(InputId(42), sek).unwrap();
    valid.bind(InputId(17), sek).unwrap();
    let plan = valid.compile().unwrap();
    println!(
        "Plan size {} bytes inline, {} bytes of input IDs",
        size_of::<ExecutionPlan>(),
        size_of_val(plan.inputs())
    );
    drop(plan);
    measure("valid", &valid);

    let mut invalid = Model::subtract(RootId(1), InputId(42), InputId(17));
    invalid.bind(InputId(42), sek).unwrap();
    measure("unbound", &invalid);
    invalid.bind(InputId(17), eur).unwrap();
    measure("mismatched", &invalid);
}
