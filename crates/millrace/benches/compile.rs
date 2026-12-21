//! Measure lowering and plan teardown separately from model construction.

#[path = "../examples/rebalance/fund.rs"]
mod fund;

use std::hint::black_box;
use std::time::Instant;

use millrace::{
    BinaryOp, Currency, ExecutionPlan, Expression, InputId, Model, NumberDomain, Operand,
    QuantityType, RootId, Unit, compile_outputs,
};

const RESULT: RootId = RootId(1);
const WARMUP: usize = 10_000;
const ITERATIONS: usize = 500_000;
const REPETITIONS: usize = 7;

fn measure(label: &str, model: &Model, roots: &[RootId], iterations: usize) {
    let run = |count| {
        let start = Instant::now();
        for _ in 0..count {
            let _ = black_box(compile_outputs(black_box(model), roots));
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
        "{label} ns/compile (min, median, max) {:.1}, {:.1}, {:.1}",
        samples[0],
        samples[REPETITIONS / 2],
        samples[REPETITIONS - 1]
    );
}

fn subtraction() -> Model {
    let mut model = Model::new();
    model
        .define(
            RESULT,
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
}

fn report(model: &Model, roots: &[RootId]) {
    let plan = compile_outputs(model, roots).unwrap();
    println!(
        "Plan size {} bytes inline, {} bytes of inputs, {} bytes of steps, {} bytes of outputs, {} allocated bytes",
        size_of::<ExecutionPlan>(),
        size_of_val(plan.inputs()),
        size_of_val(plan.steps()),
        size_of_val(plan.outputs()),
        plan.allocated_bytes()
    );
}
