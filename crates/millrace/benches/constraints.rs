//! One shared comparison, many independently revisioned fund premises.
#[path = "../examples/rebalance/fund.rs"]
mod fund;

use millrace::{
    AssumptionCategory, AssumptionContentIr, AssumptionId, AssumptionIr, AssumptionRef,
    BinaryOperator, Comparison, ConstraintIr, ConstraintRole, ConstraintUseIr, Diagnostic,
    DiagnosticCode, ExpressionId, ExpressionIr, ModelBuilder, OperandIr, PredicateIr,
    ResolvedConstraint, RootId, analyze_constraints, validate_outputs,
};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::alloc::System;
use std::hint::black_box;
use std::time::Instant;

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn build(count: u64, root: RootId, role: ConstraintRole, stale: bool) -> ModelBuilder {
    let mut model = fund::build_model().unwrap();
    let sum = ExpressionId(100);
    let one = ExpressionId(101);
    model
        .define_expression(
            sum,
            ExpressionIr::binary(
                BinaryOperator::Add,
                OperandIr::Input(fund::WEIGHT_A),
                OperandIr::Input(fund::WEIGHT_B),
            ),
        )
        .unwrap();
    model.define_expression(one, ExpressionIr::One).unwrap();
    for i in 1..=count {
        let reference = AssumptionRef {
            id: AssumptionId(100 + i),
            revision: 1,
        };
        model
            .declare_assumption(AssumptionIr {
                reference,
                name: "weights".into(),
                category: AssumptionCategory::Scenario,
                statement: "weights sum to at most one".into(),
                scope: "fund".into(),
                origin: file!().into(),
                rationale: "measure sharing".into(),
                content: AssumptionContentIr::Constraint(ConstraintIr {
                    guard: Some(OperandIr::Input(fund::OPEN)),
                    predicate: PredicateIr::Compare {
                        left: OperandIr::Expression(sum),
                        op: Comparison::AtMost,
                        right: OperandIr::Expression(one),
                    },
                }),
            })
            .unwrap();
        let revision = if stale && i == count { 2 } else { 1 };
        model
            .attach_constraint(ConstraintUseIr {
                root,
                reference: AssumptionRef {
                    revision,
                    ..reference
                },
                role,
            })
            .unwrap();
    }
    model
}

fn measure<T>(name: &str, repeat: usize, run: impl Fn() -> T) {
    let region = Region::new(ALLOCATOR);
    let first = Instant::now();
    let result = black_box(run());
    let first_ns = first.elapsed().as_nanos();
    let stats = region.change();
    let retained = stats.bytes_allocated - stats.bytes_deallocated;
    drop(result);
    let total = region.change();
    assert_eq!(total.bytes_allocated, total.bytes_deallocated);
    let mut samples = [0; 7];
    for sample in &mut samples {
        let start = Instant::now();
        for _ in 0..repeat {
            black_box(run());
        }
        *sample = start.elapsed().as_nanos() / repeat as u128;
    }
    samples.sort_unstable();
    println!(
        "{name} first={first_ns} ns={samples:?} calls={} grow={} requested={} retained={retained}",
        stats.allocations, stats.reallocations, stats.bytes_allocated
    );
}

fn main() {
    println!(
        "declaration={} resolved={}",
        size_of::<AssumptionIr>(),
        size_of::<ResolvedConstraint>()
    );
    let root = fund::OUTPUTS[1];
    for (count, repeat) in [(1, 10000), (128, 1000), (4096, 25)] {
        let region = Region::new(ALLOCATOR);
        let start = Instant::now();
        let model = build(count, root, ConstraintRole::Candidate, false);
        let build_ns = start.elapsed().as_nanos();
        let stats = region.change();
        println!(
            "count={count} build_ns={build_ns} model_calls={} model_bytes={}",
            stats.allocations,
            stats.bytes_allocated - stats.bytes_deallocated
        );
        let text = "require\n".repeat(count as usize);
        let source = millrace::SourceFile {
            revision: millrace::SourceRevision {
                file: 1,
                revision: 1,
            },
            text: &text,
        };
        measure("locations", repeat, || {
            let mut entries = Vec::with_capacity(count as usize);
            for (i, usage) in model.as_ir().constraints.candidates_for(root).enumerate() {
                let key = millrace::DiagnosticSite::Constraint(usage.root, usage.reference);
                entries.push((key, source.span(i * 8..i * 8 + 7).unwrap()));
            }
            millrace::SourceMap::new(entries).unwrap()
        });
        measure("selected", repeat, || {
            let selection = analyze_constraints(black_box(model.as_ir()), &[root]).unwrap();
            assert_eq!(selection.constraints().len(), count as usize);
            assert_eq!(selection.dependencies().definitions().len(), 19);
            selection
        });
        measure("unselected", 10000, || {
            let selection =
                analyze_constraints(black_box(model.as_ir()), &[fund::OUTPUTS[0]]).unwrap();
            assert!(selection.constraints().is_empty());
            selection
        });
        measure("validate", 10000, || {
            validate_outputs(black_box(model.as_ir()), &[root]).unwrap()
        });
        drop(model);
        let invalid = build(count, root, ConstraintRole::Required, true);
        measure("stale", repeat, || {
            let error = validate_outputs(black_box(invalid.as_ir()), &[root])
                .err()
                .unwrap();
            assert_eq!(error.code(), DiagnosticCode::InvalidPremise);
            error
        });
    }
}
