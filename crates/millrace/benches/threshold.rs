//! Compare the cost of deriving a condition once and reusing its exact bound.
#[path = "../examples/rebalance/fund.rs"]
mod fund;
#[path = "../examples/rebalance/threshold.rs"]
mod threshold;

use std::alloc::System;
use std::hint::black_box;
use std::time::Instant;

use millrace::{
    BinaryOperator, ColumnId, DerivationRule, DerivationStep, ExpressionId, ExpressionIr, InputId,
    ModelBuilder, OperandIr, QuantityType, RootId, ScalarValue, ThresholdQuery, Unit,
    derive_threshold, validate_outputs,
};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn measure<T>(op: impl FnOnce() -> T) -> (T, Stats, u128) {
    let region = Region::new(ALLOCATOR);
    let start = Instant::now();
    let value = black_box(op());
    let ns = start.elapsed().as_nanos();
    (value, region.change(), ns)
}

fn probe(
    model: &ModelBuilder,
    query: ThresholdQuery,
    background: &[(ColumnId, ScalarValue)],
    limit: usize,
    repeat: usize,
) {
    let (selected, setup, validation) =
        measure(|| validate_outputs(model.as_ir(), &[query.root]).unwrap());
    let build = || derive_threshold(black_box(&selected), query, background, limit).unwrap();
    let (warm, traffic, first) = measure(build);
    let retained = traffic.bytes_allocated - traffic.bytes_deallocated;
    let count = warm.steps().len();
    let complete = warm.is_complete();
    println!(
        "nodes={} limit={limit} steps={count} complete={complete} validation_ns={validation} setup_bytes={} first_ns={first} calls={} grow={} requested={} retained={retained}",
        selected.expression_types().len(),
        setup.bytes_allocated,
        traffic.allocations,
        traffic.reallocations,
        traffic.bytes_allocated
    );
    assert!(count <= limit);
    assert_eq!(complete, limit != 2);
    drop(warm);
    let mut samples = [0; 7];
    let mut teardown = [0; 7];
    for i in 0..7 {
        let mut elapsed = 0;
        let mut release = 0;
        for _ in 0..repeat {
            let (proof, stats, ns) = measure(build);
            assert_eq!(stats, traffic);
            assert_eq!(proof.steps().len(), count);
            assert_eq!(proof.is_complete(), complete);
            let ((), freed, drop_ns) = measure(|| drop(proof));
            assert_eq!(freed.bytes_deallocated, retained);
            elapsed += ns;
            release += drop_ns;
        }
        samples[i] = elapsed / repeat as u128;
        teardown[i] = release / repeat as u128;
    }
    samples.sort_unstable();
    teardown.sort_unstable();
    println!(
        "repeat={repeat} derive_ns={samples:?} drop_ns={}",
        teardown[3]
    );
}

fn synthetic(depth: u64, diamond: bool) -> ModelBuilder {
    let mut model = ModelBuilder::new();
    model
        .bind_quantity_column(InputId(1), QuantityType::rational(Unit::Scalar))
        .unwrap();
    model
        .define_expression(ExpressionId(1), ExpressionIr::One)
        .unwrap();
    let one = OperandIr::Expression(ExpressionId(1));
    let mut value = OperandIr::Input(InputId(1));
    let mut last = ExpressionId(1);
    let mut add = |op, a, b| {
        last.0 += 1;
        model
            .define_expression(last, ExpressionIr::binary(op, a, b))
            .unwrap();
        OperandIr::Expression(last)
    };
    for _ in 0..depth {
        let left = add(BinaryOperator::Add, value, one);
        if diamond {
            let right = add(BinaryOperator::Add, one, value);
            value = add(BinaryOperator::Max, left, right);
        } else {
            value = left;
        }
    }
    model.declare_output(RootId(1), last).unwrap();
    model
}

fn main() {
    println!("step_bytes={}", size_of::<DerivationStep>());
    let model = fund::build_model().unwrap();
    let query = threshold::query();
    let fixed = threshold::background(10_000_000, 2500);
    probe(&model, query, &fixed, 64, 10000);
    probe(&model, query, &fixed, 2, 10000);
    let selected = validate_outputs(model.as_ir(), &[query.root]).unwrap();
    let proof = derive_threshold(&selected, query, &fixed, 64).unwrap();
    let DerivationRule::Select { when_true, .. } = proof.steps()[0].rule else {
        panic!("guard")
    };
    let threshold = proof.conclusion(when_true).unwrap();
    assert_eq!(
        threshold.bound.at(2.into()).unwrap(),
        millrace::Rational::new(1, 240).unwrap()
    );
    let mut times = [0; 7];
    for pass in 0..=times.len() {
        let ((), traffic, ns) = measure(|| {
            for i in 0..100_000 {
                black_box(threshold.bound.at(black_box((1 + i % 3).into())).unwrap());
            }
        });
        assert_eq!(traffic, Stats::default());
        if pass != 0 {
            times[pass - 1] = ns / 100_000;
        }
    }
    times.sort_unstable();
    println!("reuse_ns={times:?}");
    let query = ThresholdQuery {
        root: RootId(1),
        unit: Unit::Scalar,
        parameter: None,
        minimum: 1.into(),
    };
    for (depth, repeat) in [(100, 1000), (10_000, 10), (100_000, 1)] {
        probe(
            &synthetic(depth, false),
            query,
            &[],
            depth as usize + 1,
            repeat,
        );
    }
    probe(&synthetic(16, true), query, &[], 4096, 100);
}
