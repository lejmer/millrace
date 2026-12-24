//! Full C7 deadline path, including cash, mail, VM, evidence and publication.
#[path = "../examples/rebalance/fund.rs"]
mod fund;
#[path = "../tests/schedule/host.rs"]
mod host;
#[path = "../examples/settlement/scenario.rs"]
mod scenario;

use std::alloc::System;
use std::hint::black_box;
use std::time::Instant;

use millrace::{
    ActivationError, ArithmeticError, BytecodeBackend, Column, ColumnId, DeliveryId, DeliveryIr,
    EvalError, ExecutionPlan, ExpressionIr, LogicalInstant, OccurrenceId, OccurrenceIr,
    OpeningBalances, PlanInput, PlanOperand, PlanStep, PreparedModel, RESULT_VERSION, Selection,
    SettlementRun, Target, compile_output, compile_outputs, compile_settlement, project_results,
};
use millrace_bytecode::{BytecodeInstruction, BytecodeSource};
use millrace_bytecode_emitter::emit_bytecode;
use scenario::{
    AMOUNT, CASH, CHECKER, CONTRACT, DEADLINE, DUE, FUND, NOTICE, POLICY, SHORTFALL, Timing,
};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn at(i: u64) -> LogicalInstant {
    LogicalInstant {
        second: DEADLINE + i,
        batch: 0,
    }
}

fn timing(n: u64) -> Timing {
    Timing {
        settlement: at(n / 2),
        check_batch: 0,
        notice: at(n / 2 + 1),
    }
}

fn prepare<'p>(plan: &'p ExecutionPlan, width: usize) -> PreparedModel<'p> {
    let code = emit_bytecode(plan, 1000).unwrap();
    let region = Region::new(ALLOCATOR);
    let start = Instant::now();
    let prepared = PreparedModel::prepare(
        plan,
        &BytecodeBackend {
            instruction_limit: 1000,
        },
        Target {
            max_lanes: width.try_into().unwrap(),
        },
    )
    .unwrap();
    let elapsed = start.elapsed();
    let stats = region.change();
    println!(
        "width={width} plan={} inputs={} steps={} instructions={} program={} worker_payload={} prepare={elapsed:?} retained={} {stats:?}",
        plan.allocated_bytes(),
        plan.inputs().len(),
        plan.steps().len(),
        code.instructions().len(),
        code.allocated_bytes(),
        prepared.scratch_layout().bytes,
        stats.bytes_allocated - stats.bytes_deallocated
    );
    prepared
}

fn sweep<const REUSE: bool>(
    opening: &OpeningBalances<'_>,
    model: &PreparedModel<'_>,
    n: u64,
) -> (Stats, Stats, f64, f64) {
    let setup = Region::new(ALLOCATOR);
    let clock = Instant::now();
    let mut queue = SettlementRun::new(opening);
    let mut reusable = REUSE.then(|| host::bind_checker(model, 0, 0).unwrap());
    let setup_us = clock.elapsed().as_secs_f64() * 1e6;
    let init = setup.change();
    let region = Region::new(ALLOCATOR);
    let clock = Instant::now();
    let mut notices = 0;
    for i in 0..n {
        let batch = queue.stage_next(u64::MAX).unwrap().unwrap();
        let mail = batch.inbox(CHECKER, DUE).next().unwrap();
        let cash = batch.balance(CHECKER, FUND).unwrap();
        let due = host::amount(&mail);
        let mut fresh;
        let run = if let Some(run) = &mut reusable {
            host::load_checker(run, cash, due).unwrap();
            run
        } else {
            fresh = host::bind_checker(model, cash, due).unwrap();
            &mut fresh
        };
        let (committed, result) = batch
            .stage_check(run, Selection::Dense { start: 0, count: 1 })
            .unwrap()
            .commit();
        assert_eq!(committed.instant(), at(i));
        assert_eq!(committed.sequence(), i + 1);
        assert_eq!(committed.outcomes().len(), usize::from(i == n / 2));
        notices += committed.inbox(POLICY, NOTICE).len();
        let Some(Column::Integer([gap])) = result.column(SHORTFALL) else {
            panic!("missing result")
        };
        let expected_cash = if i <= n / 2 { 6000 } else { 11000 };
        assert_eq!(cash, expected_cash);
        assert_eq!(due, 10_000 + (i % 2001) as i64);
        assert_eq!(*gap, (due - expected_cash).max(0));
        assert_eq!(result.instances(), [CHECKER]);
        assert_eq!(result.sequence(), if REUSE { i + 1 } else { 1 });
        assert!(matches!(result.input(ColumnId(CASH.0)),Some(Column::Integer([v])) if *v==cash));
        assert!(matches!(result.input(ColumnId(AMOUNT.0)),Some(Column::Integer([v])) if *v==due));
        black_box(result);
    }
    let ns = clock.elapsed().as_secs_f64() * 1e9 / n as f64;
    let hot = region.change();
    if REUSE {
        assert_eq!(hot, Stats::default());
    }
    assert_eq!((queue.pending(), notices), (0, 1));
    if let Some(run) = &reusable {
        black_box(
            project_results(run, RESULT_VERSION)
                .unwrap()
                .explain(0)
                .unwrap(),
        );
    }
    drop(reusable);
    drop(queue);
    let total = setup.change();
    assert_eq!(total.bytes_allocated, total.bytes_deallocated);
    assert_eq!(total.allocations, total.deallocations);
    (init, hot, setup_us, ns)
}

fn measure<const REUSE: bool>(opening: &OpeningBalances<'_>, model: &PreparedModel<'_>, n: u64) {
    let (init, hot, _, _) = sweep::<REUSE>(opening, model, n);
    let mut times = [0.; 7];
    let mut setup = [0.; 7];
    for i in 0..7 {
        let (a, b, us, ns) = sweep::<REUSE>(opening, model, n);
        assert_eq!((init, hot), (a, b));
        times[i] = ns;
        setup[i] = us;
    }
    times.sort_by(f64::total_cmp);
    setup.sort_by(f64::total_cmp);
    println!(
        "n={n} reuse={REUSE} setup_us={setup:.2?} ns/check={times:.2?} init={init:?} hot={hot:?}"
    );
}

fn check_retries(opening: &OpeningBalances<'_>, model: &PreparedModel<'_>, n: u64) {
    let mut queue = SettlementRun::new(opening);
    let mut run = host::bind_checker(model, 0, 0).unwrap();
    let selection = Selection::Dense { start: 0, count: 1 };
    let hot = Region::new(ALLOCATOR);
    let clock = Instant::now();
    for i in 0..n {
        let payment = queue.stage_next(u64::MAX).unwrap().unwrap();
        let cash = payment.balance(CHECKER, FUND).unwrap();
        let due = host::amount(&payment.inbox(CHECKER, DUE).next().unwrap());
        host::load_checker(&mut run, cash, i64::MIN).unwrap();
        assert!(matches!(
            payment.stage_check(&mut run, selection),
            Err(ActivationError::Evaluation(EvalError::Arithmetic {
                reason: ArithmeticError::Overflow,
                ..
            }))
        ));
        host::load_checker(&mut run, cash, due).unwrap();
        {
            let _aborted = queue
                .stage_next(u64::MAX)
                .unwrap()
                .unwrap()
                .stage_check(&mut run, selection)
                .unwrap();
        }
        assert_eq!(queue.sequence(), i);
        assert_eq!(run.latest().map_or(0, |r| r.sequence()), i);
        let (batch, result) = queue
            .stage_next(u64::MAX)
            .unwrap()
            .unwrap()
            .stage_check(&mut run, selection)
            .unwrap()
            .commit();
        assert_eq!(batch.instant(), at(i));
        assert_eq!(batch.sequence(), result.sequence());
        assert!(
            matches!(result.column(SHORTFALL),Some(Column::Integer([gap])) if *gap==(due-cash).max(0))
        );
    }
    let elapsed = clock.elapsed();
    assert_eq!(hot.change(), Stats::default());
    assert_eq!(queue.pending(), 0);
    println!("n={n} failure+abort+commit={elapsed:?} allocations=0");
}

#[path = "deadlines/checkpoints.rs"]
mod checkpoints;

// Isolate the same four verified instructions from staging, evidence
// capture and settlement. Include validation, gather and publication.
fn measure_kernel(plan: &ExecutionPlan) {
    use millrace_backend::{Backend, BatchInputs, Destination, InputColumn, OutputColumn};
    let program = BytecodeBackend {
        instruction_limit: 1000,
    }
    .prepare(
        plan,
        Target {
            max_lanes: 1.try_into().unwrap(),
        },
    )
    .unwrap();
    let mut worker = program.create_worker();
    for fail in [false, true] {
        let cash = [6_000];
        let due = [if fail { i64::MIN } else { 10_000 }];
        let columns = plan
            .inputs()
            .iter()
            .map(|input| {
                let millrace::BindingSource::Column(id) = input.binding.source else {
                    panic!()
                };
                let values = match input.id {
                    AMOUNT => &due,
                    CASH => &cash,
                    _ => panic!(),
                };
                InputColumn {
                    id,
                    values: Column::Integer(values),
                }
            })
            .collect::<Vec<_>>();
        let mut times = [0.; 7];
        let hot = Region::new(ALLOCATOR);
        for pass in 0..=times.len() {
            let start = Instant::now();
            for _ in 0..100_000 {
                let mut dst = [-1];
                let result = worker.evaluate(
                    black_box(BatchInputs {
                        instances: &[CHECKER],
                        columns: &columns,
                        selection: Selection::Dense { start: 0, count: 1 },
                    }),
                    &mut [OutputColumn {
                        root: SHORTFALL,
                        values: Destination::Integer(&mut dst),
                    }],
                );
                if fail {
                    assert!(matches!(
                        result,
                        Err(EvalError::Arithmetic {
                            reason: ArithmeticError::Overflow,
                            ..
                        })
                    ));
                    assert_eq!(dst, [-1]);
                } else {
                    result.unwrap();
                    assert_eq!(dst, [4000]);
                }
            }
            if pass != 0 {
                times[pass - 1] = start.elapsed().as_secs_f64() * 1e4;
            }
        }
        assert_eq!(hot.change(), Stats::default());
        times.sort_by(f64::total_cmp);
        println!("kernel overflow={fail} ns/check={times:.2?}");
    }
}

fn main() {
    println!(
        "expression={} input={} operand={} step={} instruction={} source={}",
        size_of::<ExpressionIr>(),
        size_of::<PlanInput>(),
        size_of::<PlanOperand>(),
        size_of::<PlanStep>(),
        size_of::<BytecodeInstruction>(),
        size_of::<BytecodeSource>()
    );
    let fund = fund::build_model().unwrap();
    let plan = compile_outputs(fund.as_ir(), &fund::OUTPUTS).unwrap();
    prepare(&plan, 256);
    assert_eq!(scenario::evaluate(timing(4)).unwrap().shortfall_ore, 4000);
    for n in [10, 1000, 100_000] {
        let mut m = scenario::build(timing(n)).unwrap();
        for i in 1..n {
            let occurrence = OccurrenceId(i + 1000);
            m.declare_occurrence(
                occurrence,
                OccurrenceIr {
                    source: CONTRACT,
                    at: at(i),
                    payload: scenario::sek(10_000 + (i % 2001) as i64),
                },
            )
            .unwrap();
            m.declare_delivery(
                DeliveryId(i + 1000),
                DeliveryIr {
                    occurrence,
                    inbox: DUE,
                    available: at(i),
                    rank: None,
                },
            )
            .unwrap();
        }
        let ledger = m.as_ir().ledger.as_ref().unwrap();
        let clock = Instant::now();
        let settlement = compile_settlement(m.as_ir()).unwrap();
        let schedule = clock.elapsed();
        let clock = Instant::now();
        let expression = compile_output(m.as_ir(), SHORTFALL).unwrap();
        println!(
            "n={n} schedule={schedule:?} expression={:?}",
            clock.elapsed()
        );
        let prepared = prepare(&expression, 1);
        let opening =
            OpeningBalances::bind(&settlement, ledger.currency, ledger.openings()).unwrap();
        checkpoints::measure(&opening, &prepared, n);
        let control = host::unscheduled(m);
        let expression = compile_output(&control, SHORTFALL).unwrap();
        let prepared = prepare(&expression, 1);
        if n == 100_000 {
            measure_kernel(&expression);
        }
        measure::<false>(&opening, &prepared, n);
        measure::<true>(&opening, &prepared, n);
        check_retries(&opening, &prepared, n);
    }
}
