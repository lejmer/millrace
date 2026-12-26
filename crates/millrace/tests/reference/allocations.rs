//! Standalone probe. No test harness or other worker can contribute
//! allocator traffic while a region is being measured.
mod adapter;
mod cases;
#[path = "../../examples/rebalance/fund.rs"]
mod fund;
#[allow(dead_code)]
#[path = "../../examples/rebalance/kernels.rs"]
mod kernels;

use std::alloc::System;
use std::hint::black_box;

use millrace_backend::{BatchInputs, EvalError, Selection};
use millrace_numerics::ArithmeticError;
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};

use cases::{Results, WIDTHS, backends, fixture, fund_plan, target};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn measure<T>(operation: impl FnOnce() -> T) -> (T, Stats) {
    let region = Region::new(ALLOCATOR);
    let result = operation();

    (result, region.change())
}

fn main() {
    measure_workers();
    measure_activations();
    measure_observation();
    measure_comparison();
    measure_retained_capacity();

    // Last because the global allocator also observes Rayon teardown.
    measure_wide_team();
}

fn measure_workers() {
    let plan = fund_plan();

    for width in WIDTHS {
        let (mut p, expected) = fixture(2 * width + 1);

        let bad = 2 * width;

        p.price[bad] = i64::MAX;
        p.lot_size[bad] = 2;
        p.open[bad] = true;

        let columns = p.columns(&plan);
        let rows: Vec<_> = (0..bad).rev().step_by(2).collect();
        let dense = Selection::Dense { start: 0, count: width };
        let sparse = Selection::Sparse(&rows);
        let partial = Selection::Dense { start: 1, count: width - 1 };
        let failure = Selection::Dense { start: width + 1, count: width };

        let fault = EvalError::Arithmetic {
            instance: p.ids[bad],
            root: fund::OUTPUTS[1],
            expression: fund::COST,
            reason: ArithmeticError::Overflow,
        };

        let batch = |selection| BatchInputs { instances: &p.ids, columns: &columns, selection };

        for (name, backend) in ["scalar", "vm", "native"].into_iter().zip(
            backends()
                .into_iter()
                .chain([&kernels::fund::BACKEND as &dyn millrace::Backend]),
        ) {
            let mut out = Results::new(width);
            let lifetime = Region::new(ALLOCATOR);

            let (program, preparation) = measure(|| backend.prepare(&plan, target(width)).unwrap());

            let scratch = program.scratch_layout().bytes;

            let (mut worker, creation) = measure(|| program.create_worker());

            let mut run = |selection| out.evaluate(&mut *worker, black_box(batch(selection)));

            run(dense).unwrap();

            let (_, steady) = measure(|| {
                for _ in 0..128 {
                    run(dense).unwrap();
                    run(partial).unwrap();
                    run(Selection::Sparse(&[])).unwrap();
                    run(sparse).unwrap();
                }
            });

            let (_, retry) = measure(|| {
                for _ in 0..64 {
                    assert_eq!(run(failure), Err(fault));
                    run(sparse).unwrap();
                }
            });

            out.check(&expected, sparse);
            drop(worker);
            drop(program);

            let total = lifetime.change();

            assert_eq!(total.bytes_allocated, total.bytes_deallocated);
            assert_eq!(total.allocations, total.deallocations);
            assert_eq!(steady, Stats::default(), "{name} width {width}, warm calls");
            assert_eq!(retry, Stats::default(), "{name} width {width}, failure and retry");

            println!(
                "{name} width {width}, buffers {scratch} B, prepare {preparation:?}, worker {creation:?}, warm and retry traffic zero"
            );
        }
    }
}

fn measure_observation() {
    use millrace::{PreparedModel, RESULT_VERSION, project_results};

    let plan = fund_plan();
    let model = PreparedModel::prepare(&plan, &cases::VM, target(256)).unwrap();

    let (p, _) = fixture(65_536);

    let mut run = p.start(&model, 65_536);

    run.activate(Selection::Dense { start: 0, count: 65_536 }).unwrap();

    let (projection, view) = measure(|| project_results(&run, RESULT_VERSION).unwrap());

    assert_eq!(view, Stats::default());

    for position in [6, 7, 8] {
        let (decision, trace) = measure(|| projection.explain(position).unwrap());

        let mut out = Vec::new();

        decision.write_json(&mut out).unwrap();

        let (_, export) = measure(|| {
            for _ in 0..128 {
                out.clear();
                decision.write_json(&mut out).unwrap();
                black_box(&out);
            }
        });

        assert_eq!(export, Stats::default());

        let (_, release) = measure(|| drop(decision));

        assert_eq!(trace.bytes_allocated, trace.bytes_deallocated + release.bytes_deallocated);
        println!("observation {position} trace {trace:?} dropped {release:?} export traffic zero");
    }
}

fn measure_activations() {
    use millrace::{ActivationError, PreparedModel};

    let plan = fund_plan();

    for (name, backend) in ["scalar", "vm", "native"].into_iter().zip(
        backends()
            .into_iter()
            .chain([&kernels::fund::BACKEND as &dyn millrace::Backend]),
    ) {
        for width in [64, 256] {
            let model = PreparedModel::prepare(&plan, backend, target(width)).unwrap();
            let count = width * 4 + 1;

            for (size, capacity) in [(count + 1, count), (65_536, count), (65_536, 17)] {
                let (mut p, _) = fixture(size);

                let bad = size - 1;

                p.open[bad] = true;
                p.price[bad] = i64::MAX;
                p.lot_size[bad] = 2;

                let fault = ActivationError::Evaluation(EvalError::Arithmetic {
                    instance: p.ids[bad],
                    root: fund::OUTPUTS[1],
                    expression: fund::COST,
                    reason: ArithmeticError::Overflow,
                });

                let rows: Vec<_> = (0..capacity).map(|i| (i * 37) % bad).collect();
                let mut failed = rows.clone();

                failed[capacity - 1] = bad;

                let dense = Selection::Dense { start: 0, count: capacity };
                let sparse = Selection::Sparse(&rows);

                let (mut run, init) = measure(|| p.start(&model, capacity));

                run.activate(dense).unwrap();

                let (_, activity) = measure(|| {
                    for _ in 0..32 {
                        black_box(run.activate(dense).unwrap());
                        black_box(run.activate(sparse).unwrap());
                        assert_eq!(run.activate(Selection::Sparse(&failed)).err(), Some(fault));
                        black_box(run.activate(sparse).unwrap());
                    }
                });

                assert_eq!(run.latest().unwrap().sequence(), 97);
                assert_eq!(activity, Stats::default(), "{name} width {width}, capacity {capacity}");

                println!(
                    "runtime {name} width {width} rows {size} capacity {capacity} start {init:?} repeated traffic zero"
                );
            }
        }
    }
}

// Own the input fixture outside the measured region. Use the same exact
// number of rows for all capacities, including the zero-capacity control.
fn measure_retained_capacity() {
    use millrace::PreparedModel;

    let plan = fund_plan();
    let model = PreparedModel::prepare(&plan, &cases::VM, target(256)).unwrap();
    let n = 1_000_000;

    let (p, expected) = fixture(n);

    drop(expected);

    let mut fixed = None;

    for capacity in [0, 17, n] {
        let population = p.clone();

        let (mut run, init) = measure(|| population.start(&model, capacity));

        let (_, traffic) = measure(|| {
            let result = run.activate(Selection::Dense { start: 0, count: capacity }).unwrap();

            assert_eq!(result.instances(), &p.ids[..capacity]);
        });

        assert_eq!(traffic, Stats::default());

        let (_, release) = measure(|| drop(run));

        let retained = init.bytes_allocated - init.bytes_deallocated;

        // Subtract the zero-capacity control to exclude worker and
        // descriptor costs. One ID, one input snapshot and two output
        // sets are sufficient per reserved position in this fixture.
        let overhead = *fixed.get_or_insert(retained);

        assert_eq!(retained - overhead, (8 + 73 + 2 * 32) * capacity);
        assert_eq!(release.bytes_deallocated, retained + 81 * n);

        println!(
            "fund capacity={capacity} additional={retained} total={} init={init:?}",
            release.bytes_deallocated
        );
    }
}

fn measure_comparison() {
    use millrace::{AssumptionId, Observable, PreparedModel, RESULT_VERSION, project_results};
    use std::time::Instant;

    let plan = fund_plan();
    let model = PreparedModel::prepare(&plan, &cases::VM, target(256)).unwrap();

    let (a, _) = fixture(13);

    let mut b = a.clone();

    b.lot_size.fill(2);

    let [a, b] = [a, b].map(|p| {
        let mut run = p.start(&model, 3);

        run.activate(Selection::Sparse(&[6, 7, 10])).unwrap();

        run
    });

    let x = project_results(&a, RESULT_VERSION).unwrap();
    let y = project_results(&b, RESULT_VERSION).unwrap();

    for position in 0..3 {
        let compare = || x.compare(&y, position, AssumptionId(fund::LOT_SIZE.0)).unwrap();

        let (control, baseline) = measure(|| (x.explain(position).unwrap(), y.explain(position).unwrap()));

        let (pair, traffic) = measure(compare);

        // The pair retains both traces but reuses one replay stack and
        // the two value tables. Check the saving and the steady path.
        assert_eq!(baseline.allocations, traffic.allocations + 3);
        assert_eq!(baseline.deallocations, traffic.deallocations + 3);
        assert_eq!(traffic.reallocations, 0);
        assert!(traffic.bytes_allocated < baseline.bytes_allocated);

        assert_eq!(
            baseline.bytes_allocated - baseline.bytes_deallocated,
            traffic.bytes_allocated - traffic.bytes_deallocated
        );

        let mut scratch = millrace::ComparisonScratch::default();
        let change = AssumptionId(fund::LOT_SIZE.0);

        assert_eq!(&pair, x.compare_in(&y, position, change, &mut scratch).unwrap());

        let (_, warm) = measure(|| {
            for _ in 0..128 {
                assert_eq!(&pair, x.compare_in(&y, position, change, &mut scratch).unwrap());
            }
        });

        assert_eq!(warm, Stats::default());
        assert_eq!((&pair.left, &pair.right), (&control.0, &control.1));

        let (_, reads) = measure(|| {
            for _ in 0..128 {
                black_box(pair.observe(Observable::Positive(fund::OUTPUTS[1])).unwrap());
            }
        });

        assert_eq!(reads, Stats::default());

        let mut times = [[0.; 7]; 2];

        for pass in 0..8 {
            for j in 0..2 {
                let mode = (j + pass) % 2;
                let start = Instant::now();

                for _ in 0..1000 {
                    if mode == 0 {
                        black_box((x.explain(position).unwrap(), y.explain(position).unwrap()));
                    } else {
                        black_box(compare());
                    }
                }

                if pass != 0 {
                    times[mode][pass - 1] = start.elapsed().as_secs_f64() * 1e6;
                }
            }
        }

        for row in &mut times {
            row.sort_by(f64::total_cmp);
        }

        println!(
            "pair={position} two_ns={:.2?} compare_ns={:.2?} {traffic:?}",
            times[0], times[1]
        );
    }
}

fn measure_wide_team() {
    use millrace::{
        Column, ExecutionPlan, PlanOutput, PreparedModel, RootId,
        parallel::{Compute, Order},
    };

    let fund = fund_plan();

    let outputs = (0..96)
        .map(|i| PlanOutput {
            root: RootId(i),
            step: fund.outputs()[i as usize % 3].step,
        })
        .collect();

    let plan = ExecutionPlan::from_parts(fund.inputs().into(), fund.steps().into(), outputs).unwrap();
    let model = PreparedModel::prepare(&plan, &cases::VM, target(64)).unwrap();

    let (mut rows, expected) = fixture(1026);

    rows.open[1025] = true;
    rows.price[1025] = i64::MAX;
    rows.lot_size[1025] = 2;

    let mut run = rows.start(&model, 1025);
    let pool = Compute::with_scratch_limit(4.try_into().unwrap(), 4 << 20).unwrap();
    let mut team = run.partitioned(&pool, 4 << 20, 13);

    assert_eq!(team.partitions(), 13);

    let dense = Selection::Dense { start: 0, count: 1025 };
    let failed = Selection::Dense { start: 1, count: 1025 };
    let reverse: Vec<_> = (0..1025).rev().collect();

    team.activate(dense, Order::Forward).unwrap();

    let (_, traffic) = measure(|| {
        for _ in 0..16 {
            team.activate(dense, Order::Forward).unwrap();
            assert!(team.activate(failed, Order::Reverse).is_err());
            team.activate(Selection::Sparse(&reverse), Order::Reverse).unwrap();
        }
    });

    assert_eq!(traffic.allocations, 0);
    assert_eq!(traffic.reallocations, 0);

    let batch = team.latest().unwrap();

    assert_eq!(batch.sequence(), 33);
    assert_eq!(batch.columns().len(), 96);

    for (root, values) in batch.columns() {
        for (i, &row) in reverse.iter().enumerate() {
            let e = &expected[row];

            match (root.0 % 3, values) {
                (0, Column::Rational(v)) => assert_eq!(v[i], e.adjustment),
                (1, Column::Integer(v)) => assert_eq!(v[i], e.lots),
                (2, Column::Integer(v)) => assert_eq!(v[i], e.shares),
                _ => panic!(),
            }
        }
    }

    println!(
        "wide 96 outputs 13 partitions reserved {} traffic {traffic:?}",
        team.reserved_bytes()
    );
}
