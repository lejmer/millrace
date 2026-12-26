//! Compare complete fund decisions on identical rows. No clock reads
//! inside the worker. Validate the entire publication outside timing.
#[allow(dead_code)]
mod adapter;
#[allow(dead_code)]
mod cases;
#[allow(dead_code)]
#[path = "../../examples/economy/scenario.rs"]
mod economy;
#[path = "../../examples/rebalance/fund.rs"]
mod fund;
#[allow(dead_code)]
#[path = "../../examples/rebalance/kernels.rs"]
mod kernels;

use cases::{VM, fixture, fund_plan, target};
use millrace::{
    Backend, Column, ExecutionPlan, PreparedModel, Selection,
    dynamics::{Run, compile_scenario},
    optimization::passes::{Cache, Through, optimize},
    parallel::{Compute, Order},
    partitions::{Coordinator, Limits, execute},
};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::{alloc::System, hint::black_box, time::Instant};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn sample<T>(phase: &str, f: impl FnOnce() -> T) -> T {
    let r = Region::new(ALLOCATOR);
    let start = Instant::now();
    let result = black_box(f());
    let ns = start.elapsed().as_nanos();
    let m = r.change();

    println!(
        "{phase},{ns},{},{},{},{}",
        m.allocations,
        m.reallocations,
        m.bytes_allocated,
        m.bytes_allocated as i64 - m.bytes_deallocated as i64
    );

    result
}

fn decisions(name: &str, plan: &ExecutionPlan, backend: &dyn Backend, width: usize, n: usize, workers: usize) {
    let label = format!("{name}-{width}-{n}-{workers}");

    let model = sample(&format!("prepare-{label}"), || {
        PreparedModel::prepare(plan, backend, target(width)).unwrap()
    });

    let (p, expected) = fixture(n);

    let mut run = sample(&format!("start-{label}"), || p.start(&model, n));
    let pool = sample(&format!("pool-{label}"), || Compute::new(workers.try_into().unwrap()).unwrap());
    let mut team = sample(&format!("workers-{label}"), || run.parallel(&pool, 32 << 20));
    let dense = Selection::Dense { start: 0, count: n };
    let rows = (0..17).map(|i| n - 1 - i * 59).collect::<Vec<_>>();
    let sparse = Selection::Sparse(&rows);

    team.activate(dense, Order::Forward).unwrap();

    for (phase, s, repeat) in [
        ("dense", dense, 1),
        ("reverse", dense, 1),
        ("sparse", sparse, 256),
    ] {
        let order = if phase == "reverse" {
            Order::Reverse
        } else {
            Order::Forward
        };

        sample(&format!("{phase}-{label}"), || {
            for _ in 0..repeat {
                black_box(team.activate(s, order).unwrap());
            }
        });

        let b = team.latest().unwrap();

        let [
            Some(Column::Rational(a)),
            Some(Column::Integer(l)),
            Some(Column::Integer(u)),
        ] = fund::OUTPUTS.map(|r| b.column(r))
        else {
            panic!()
        };

        for i in 0..s.lane_count() {
            let row = s.row(i).unwrap();
            let e = &expected[row];

            assert_eq!(b.instances()[i].0, 1000 + row as u64);
            assert_eq!((a[i], l[i], u[i]), (e.adjustment, e.lots, e.shares));
        }
    }
}

fn recover() {
    let p = compile_scenario(economy::economy(400, economy::stochastic())).unwrap();
    let studies = [0, 1, 2, 3].map(|replicate| (&p, millrace::dynamics::Realisation { replicate, ..p.realisation }));

    let limits = Limits {
        partitions: 4,
        dependencies: 16,
        cut_bytes: 1 << 20,
        message_bytes: 1 << 18,
        attempts: 2,
        steps: 1024,
    };

    let mut c = Coordinator::new(&studies, limits).unwrap();

    c.begin(7).unwrap();

    let mut bytes = 0;

    for i in 0..4 {
        let request = c.dispatch(i, &[]).unwrap();
        let result = execute(&p, &mut (), limits, &request, || false).unwrap();

        c.receive(&result).unwrap();
        bytes += request.len() + result.len();
    }

    c.publish(7).unwrap();

    let saved = sample("save-cut", || c.checkpoint().unwrap());
    let mut c = sample("restore-cut", || Coordinator::restore(&studies, limits, &saved).unwrap());

    c.begin(11).unwrap();

    let lost = c.dispatch(0, &[]).unwrap();

    let retry = sample("retry", || {
        let msg = c.dispatch(0, &[]).unwrap();

        execute(&p, &mut (), limits, &msg, || false).unwrap()
    });

    c.receive(&retry).unwrap();

    for i in 1..4 {
        let request = c.dispatch(i, &[]).unwrap();
        let result = execute(&p, &mut (), limits, &request, || false).unwrap();

        c.receive(&result).unwrap();
    }

    c.publish(11).unwrap();

    for (i, &(_, driver)) in studies.iter().enumerate() {
        let mut r = Run::replicate(&p, &[], driver).unwrap();

        for tick in [7, 11] {
            r.advance(tick, &mut ()).unwrap()
        }

        assert_eq!(c.read(i).unwrap().checkpoint().unwrap(), r.checkpoint().unwrap());
    }

    println!("transport,{bytes},{},{},{}", saved.len(), lost.len(), retry.len());
}

fn imbalance(plan: &ExecutionPlan) {
    let m = PreparedModel::prepare(plan, &VM, target(256)).unwrap();

    let (mut p, _) = fixture(65536);

    p.open[..32768].fill(true);
    p.open[32768..].fill(false);

    let mut run = p.start(&m, 65536);

    for i in [0, 1] {
        let s = Selection::Dense { start: i * 32768, count: 32768 };

        run.activate(s).unwrap();

        sample(&format!("partition-{i}"), || {
            black_box(run.activate(s).unwrap());
        });
    }

    // Request just the guarded output so the expensive arm can be
    // completely idle on the last three quarters. Compare identical selections.
    let model = fund::build_model().unwrap();
    let shares = fund::OUTPUTS[2];
    let guarded = millrace::compile_outputs(model.as_ir(), &[shares]).unwrap();
    let model = PreparedModel::prepare(&guarded, &VM, target(256)).unwrap();

    let (mut rows, _) = fixture(65536);

    rows.open[..16384].fill(true);
    rows.open[16384..].fill(false);

    let mut run = rows.start(&model, 65536);

    let pool = Compute::with_scratch_limit(4.try_into().unwrap(), 32 << 20).unwrap();
    let s = Selection::Dense { start: 0, count: 65536 };

    let Some(Column::Integer(reference)) = run.activate(s).unwrap().column(shares) else {
        panic!()
    };

    let expected = reference.to_vec();

    for partitions in [4, 16] {
        let mut team = run.partitioned(&pool, 32 << 20, partitions);

        assert_eq!(team.partitions(), partitions);
        println!("reserved-{partitions},{}", team.reserved_bytes());
        team.activate(s, Order::Forward).unwrap();

        sample(&format!("skew-{partitions}"), || {
            for _ in 0..8 {
                black_box(team.activate(s, Order::Forward).unwrap());
            }
        });

        let result = team.latest().unwrap();

        let Some(Column::Integer(observed)) = result.column(shares) else {
            panic!()
        };

        assert_eq!(observed, expected);
        assert!(result.instances().iter().enumerate().all(|(i, id)| id.0 == 1000 + i as u64));
    }

    assert_eq!(pool.reserved_bytes(), 0);
}

fn partial_edit() {
    use millrace::{
        BinaryOperator, ExpressionId, PlanOperand, PlanOperation, PlanOutput, PlanStep, PlanStepId, QuantityType,
        RootId, Unit,
    };

    let plan = |changed: bool| {
        let q = QuantityType::rational(Unit::Scalar);
        let mut steps = Vec::new();
        let mut outputs = Vec::new();

        for i in 0..2048 {
            let first = steps.len();

            let input = if changed && i == 0 {
                PlanOperation::Zero(q)
            } else {
                PlanOperation::One
            };

            for operation in [
                input,
                PlanOperation::One,
                PlanOperation::Binary {
                    op: BinaryOperator::Add,
                    left: PlanOperand::Result(PlanStepId(first)),
                    right: PlanOperand::Result(PlanStepId(first + 1)),
                },
            ] {
                steps.push(PlanStep {
                    source: ExpressionId(steps.len() as u64),
                    ty: q.into(),
                    operation,
                });
            }

            outputs.push(PlanOutput { root: RootId(i), step: PlanStepId(first + 2) });
        }

        ExecutionPlan::from_parts(Box::new([]), steps.into(), outputs.into()).unwrap()
    };

    let a = plan(false);
    let b = plan(true);
    let mut cache = Cache::default();

    cache.get(&a, Through::Fold, 8192).unwrap();

    let cold = sample("cold-edit", || optimize(&b, Through::Fold, 8192).unwrap());

    sample("partial-edit", || {
        black_box(cache.get(&b, Through::Fold, 8192).unwrap());
    });

    println!("facts,{},{}", cache.reused_steps(), cache.retained_bytes());
    assert_eq!(cold.plan(), cache.get(&b, Through::Fold, 8192).unwrap().plan());
}

fn main() {
    partial_edit();

    let plan = fund_plan();
    let revision = sample("optimize", || optimize(&plan, Through::Share, 4096).unwrap());

    println!(
        "tables,{},{},{}",
        plan.steps().len(),
        revision.plan().steps().len(),
        revision.retained_bytes()
    );

    let mut cache = Cache::default();

    cache.get(&plan, Through::Share, 4096).unwrap();

    sample("cached-10000", || {
        for _ in 0..10000 {
            black_box(cache.get(black_box(&plan), Through::Share, 4096).unwrap());
        }
    });

    sample("invalidate", || {
        black_box(cache.get(revision.plan(), Through::Share, 4096).unwrap());
    });

    let source = sample("emit-native", || millrace::native::generate(&plan).unwrap());

    println!("source,{}", source.len());
    recover();
    imbalance(&plan);

    for (name, backend) in [
        ("vm", &VM as &dyn Backend),
        ("native", &kernels::fund::BACKEND),
    ] {
        let program = backend.prepare(&plan, target(1024)).unwrap();

        sample(&format!("worker-{name}"), || program.create_worker());

        sample(&format!("cached-layout-{name}"), || {
            for _ in 0..10000 {
                black_box(black_box(&program).scratch_layout());
            }
        });
    }

    for n in [1024, 65536] {
        decisions("vm", &plan, &VM, 64, n, 1);
        decisions("vm", &plan, &VM, 64, n, 4);
    }

    for (label, b) in [
        ("vm", &VM as &dyn Backend),
        ("native", &kernels::fund::BACKEND),
    ] {
        for workers in [1, 2, 4, 8] {
            decisions(label, &plan, b, 1024, 1_000_000, workers);
        }
    }

    decisions("optimized", revision.plan(), &VM, 1024, 1_000_000, 1);
    decisions("native", &plan, &kernels::fund::BACKEND, 64, 65536, 1);
    decisions("scalar", &plan, &adapter::ScalarBackend, 1024, 65_536, 1);
}
