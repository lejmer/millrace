//! Measure lowering and plan teardown separately from model construction.

#[path = "../examples/rebalance/fund.rs"]
mod fund;

use std::hint::black_box;
use std::time::Instant;

use millrace::{
    BinaryOp, Currency, ExecutionPlan, Expression, ExpressionId, InputId, Model, NumberDomain,
    Operand, QuantityType, RootId, Unit, analyze, analyze_values, compile_outputs, lower,
};

const RESULT: RootId = RootId(1);
const WARMUP: usize = 10_000;
const ITERATIONS: usize = 500_000;
const REPETITIONS: usize = 7;

fn measure(label: &str, model: &Model, roots: &[RootId], iterations: usize) {
    sample(label, iterations, || {
        let _ = black_box(compile_outputs(black_box(model.ir()), roots));
    });
}

fn sample(label: &str, iterations: usize, work: impl Fn()) {
    let run = |count| {
        let start = Instant::now();
        for _ in 0..count {
            work();
        }
        start.elapsed().as_secs_f64() * 1e9 / count as f64
    };
    run(WARMUP);
    let mut samples = [0.0; REPETITIONS];
    for sample in &mut samples {
        *sample = run(iterations);
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{label} ns/call (min, median, max) {:.1}, {:.1}, {:.1}",
        samples[0],
        samples[REPETITIONS / 2],
        samples[REPETITIONS - 1]
    );
}

fn subtraction() -> Model {
    let mut model = Model::new();
    model.output(RESULT, ExpressionId(101)).unwrap();
    model
        .define(
            ExpressionId(101),
            Expression::binary(
                BinaryOp::Subtract,
                Operand::Input(InputId(42)),
                Operand::Input(InputId(17)),
            ),
        )
        .unwrap();
    model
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
    let mut valid = subtraction();
    valid.bind(InputId(42), sek).unwrap();
    valid.bind(InputId(17), sek).unwrap();
    report(&valid, &[RESULT]);
    measure("valid", &valid, &[RESULT], ITERATIONS);

    let mut invalid = subtraction();
    invalid.bind(InputId(42), sek).unwrap();
    measure("unbound", &invalid, &[RESULT], ITERATIONS);
    invalid.bind(InputId(17), eur).unwrap();
    measure("mismatched", &invalid, &[RESULT], ITERATIONS);

    let fund = fund::model().unwrap();
    report(&fund, &fund::OUTPUTS);
    measure("fund", &fund, &fund::OUTPUTS, 50_000);
    let checked = analyze(fund.ir(), &fund::OUTPUTS).unwrap();
    sample("fund validation", 50_000, || {
        let _ = black_box(analyze(black_box(fund.ir()), &fund::OUTPUTS));
    });
    sample("fund value analysis", 50_000, || {
        black_box(analyze_values(black_box(&checked)));
    });
    sample("fund lowering", 50_000, || {
        black_box(lower(black_box(&checked)));
    });
}

fn report(model: &Model, roots: &[RootId]) {
    let plan = compile_outputs(model.ir(), roots).unwrap();
    println!(
        "Plan size {} bytes inline, {} bytes of inputs, {} bytes of steps, {} bytes of outputs, {} allocated bytes",
        size_of::<ExecutionPlan>(),
        size_of_val(plan.inputs()),
        size_of_val(plan.steps()),
        size_of_val(plan.outputs()),
        plan.allocated_bytes()
    );
}
