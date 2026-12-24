//! Live children and selected evidence against exact replay of the same runs.
#[path = "../examples/rebalance/fund.rs"]
pub mod fund;
#[path = "../examples/rebalance/population.rs"]
mod population;
#[path = "../examples/settlement/scenario.rs"]
pub mod scenario;

use millrace::{
    AssumptionId, BytecodeBackend, CheckpointError, ColumnId, ComparisonError, DecisionComparison,
    Difference, LogicalInstant, NumericalBinding, Observable, OpeningBalances, PreparedModel,
    RESULT_VERSION, ReplayContext, ReplayRevision, ReplayRun, ScalarValue, Selection, Target,
    compile_outputs, compile_settlement, project_results,
};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};
use std::alloc::System;
use std::hint::black_box;
use std::time::Instant;

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const REV: ReplayRevision = ReplayRevision {
    model: 1,
    data: 1,
    calendar: 1,
};
const ONE: Selection<'static> = Selection::Dense {
    start: 10,
    count: 1,
};
const LOT: AssumptionId = AssumptionId(fund::LOT_SIZE.0);
const RECORD: usize = 36; // dense selection, rational adjustment, lots and shares

fn measure<T>(op: impl FnOnce() -> T) -> (T, Stats, u128) {
    let region = Region::new(ALLOCATOR);
    let start = Instant::now();
    let result = black_box(op());
    let ns = start.elapsed().as_nanos();
    (result, region.change(), ns)
}

// Retain the final sample. All earlier samples are destroyed before the next.
fn probe<T>(label: &str, mut op: impl FnMut() -> T) -> T {
    let (warm, expected, _) = measure(&mut op);
    drop(warm);
    let mut times = [0; 7];
    let mut drops = [0; 7];
    for (time, teardown) in times.iter_mut().zip(&mut drops) {
        let (value, stats, ns) = measure(&mut op);
        assert_eq!(expected, stats);
        *time = ns;
        let ((), freed, ns) = measure(|| drop(value));
        assert_eq!(
            stats.bytes_allocated,
            stats.bytes_deallocated + freed.bytes_deallocated
        );
        *teardown = ns;
    }
    times.sort_unstable();
    drops.sort_unstable();
    println!(
        "{label} ns={times:?} drop_ns={} calls={} realloc={} allocated={} retained={}",
        drops[3],
        expected.allocations,
        expected.reallocations,
        expected.bytes_allocated,
        expected.bytes_allocated - expected.bytes_deallocated
    );
    op()
}

fn run(context: ReplayContext<'_>, n: usize) -> ReplayRun<'_> {
    let mut parent = context.start(1, n * RECORD).unwrap();
    let ((), traffic, _) = measure(|| advance(&mut parent, n, 0));
    assert_eq!(traffic, Stats::default());
    parent
}

fn advance(run: &mut ReplayRun<'_>, n: usize, change: usize) {
    for step in 1..=n {
        if step == change {
            run.edit(ColumnId(fund::LOT_SIZE.0), 10, ScalarValue::Integer(2))
                .unwrap();
        }
        run.activate(ONE).unwrap();
    }
}

fn branches(context: ReplayContext<'_>, n: usize, k: usize) {
    println!("prefix={n} children={k}");
    let parent = probe("parent", || run(context, n));
    let cut = probe("seal", || parent.branch_point());
    assert_eq!(cut.checkpoint().as_bytes().len(), 144 + n * RECORD);
    let full = || {
        (2..2 + k as u64)
            .map(|id| context.branch(cut.checkpoint(), id, RECORD).unwrap())
            .collect::<Vec<_>>()
    };
    let live = || {
        (2..2 + k as u64)
            .map(|id| cut.branch(id, RECORD).unwrap())
            .collect::<Vec<_>>()
    };
    drop(probe("recover", full));
    let mut children = probe("fork", live);
    let ((), traffic, _) = measure(|| {
        for child in &mut children {
            advance(child, 1, 0);
        }
    });
    assert_eq!(traffic, Stats::default());
    for (i, child) in children.iter().enumerate() {
        let mut reference = context
            .branch(cut.checkpoint(), 2 + i as u64, RECORD)
            .unwrap();
        advance(&mut reference, 1, 0);
        assert_eq!(
            child.checkpoint().as_bytes(),
            reference.checkpoint().as_bytes()
        );
    }
}

fn evidence(a: &ReplayRun<'_>, b: &ReplayRun<'_>, changed: bool) -> Option<DecisionComparison> {
    let x = project_results(a.simulation().unwrap(), RESULT_VERSION).unwrap();
    let y = project_results(b.simulation().unwrap(), RESULT_VERSION).unwrap();
    let pair = x.compare(&y, 0, LOT);
    if !changed {
        assert!(matches!(pair, Err(ComparisonError::UnchangedPremise(LOT))));
        return None;
    }
    let pair = pair.unwrap();
    assert_eq!(pair.first_effect, Some(fund::COST));
    let lots = fund::OUTPUTS[1];
    assert_eq!(
        pair.observe(Observable::Value(lots)).unwrap(),
        [2, 1].map(ScalarValue::Integer)
    );
    assert_eq!(
        pair.observe(Observable::Positive(lots)).unwrap(),
        [ScalarValue::Boolean(true); 2]
    );
    Some(pair)
}

fn compare(context: ReplayContext<'_>, n: usize, tail: usize, change: usize) {
    println!("prefix={n} tail={tail} change={change}");
    let parent = run(context, n);
    let cut = parent.branch_point();
    let mut a = cut.branch(2, tail * RECORD + 32).unwrap();
    let mut b = cut.branch(3, tail * RECORD + 32).unwrap();
    advance(&mut a, tail, 0);
    advance(&mut b, tail, change);
    let reference = probe("trace", || a.first_divergence(&b).unwrap());
    assert_eq!(
        reference,
        probe("suffix", || cut.first_divergence(&a, &b).unwrap())
    );
    if change == 0 {
        assert_eq!(reference, None);
    } else {
        let d = reference.unwrap();
        assert_eq!(d.commit, (n + change) as u64);
        assert!(
            matches!(d.difference,Difference::Input {column, ..} if column == ColumnId(fund::LOT_SIZE.0))
        );
    }
    // Ask exactly the same selected question after recovery and while live.
    let x = a.checkpoint();
    let y = b.checkpoint();
    let verified = probe("restored_evidence", || {
        evidence(
            &context.restore(&x, 0).unwrap(),
            &context.restore(&y, 0).unwrap(),
            change != 0,
        )
    });
    assert_eq!(verified, probe("direct", || evidence(&a, &b, change != 0)));
}

fn controls(
    context: ReplayContext<'_>,
    other: ReplayContext<'_>,
    revised: ReplayContext<'_>,
    resized: ReplayContext<'_>,
    replanned: ReplayContext<'_>,
    selected: ReplayContext<'_>,
) {
    let settle = |r: &mut ReplayRun<'_>| {
        while let Some(attempt) = r.stage_next(u64::MAX).unwrap() {
            attempt.commit().unwrap();
        }
    };
    let mut a = run(context, 10_000);
    let mut b = run(other, 10_000);
    settle(&mut a);
    settle(&mut b);
    let point = a.branch_point();
    let x = point.branch(2, 0).unwrap();
    let y = b.branch_point().branch(3, 0).unwrap();
    for (name, ctx, reason) in [
        ("opening", other, "initial data or capacity"),
        ("revision", revised, "authored revisions"),
        ("capacity", resized, "initial data or capacity"),
        ("calendar", replanned, "settlement plan"),
        ("selection", selected, "numerical plan"),
    ] {
        let ((), stats, _) = measure(|| {
            for _ in 0..1000 {
                assert!(matches!(
                    black_box(&ctx).branch(point.checkpoint(), 4, 0),
                    Err(CheckpointError::Incompatible(actual)) if actual == reason
                ));
            }
        });
        assert_eq!(stats, Stats::default());
        println!("{name} rejected=1000");
    }
    let full = probe("payment", || x.first_divergence(&y).unwrap());
    assert_eq!(
        full,
        probe("fallback", || point.first_divergence(&x, &y).unwrap())
    );
    let d = full.unwrap();
    assert_eq!(d.commit, 10_001);
    let Difference::Payment(Some(l), Some(r)) = d.difference else {
        panic!("expected payment")
    };
    assert_eq!((l.opening_cash, r.opening_cash), (8000, 0));
}

fn main() {
    println!("run_bytes={}", size_of::<ReplayRun>());
    let data = population::read(include_str!("../../../docs/fixtures/rebalance.csv")).unwrap();
    assert_eq!(data.labels[10], "two_lots");
    let model = fund::build_model().unwrap();
    let make = |batch| {
        let mut ir = scenario::build(scenario::Timing {
            settlement: LogicalInstant {
                second: scenario::DEADLINE,
                batch,
            },
            check_batch: 1,
            notice: LogicalInstant {
                second: scenario::DEADLINE + 120,
                batch: 0,
            },
        })
        .unwrap()
        .into_ir();
        ir.checks.clear();
        ir
    };
    let ir = make(0);
    let plan = probe("calendar", || compile_settlement(&ir).unwrap());
    let expression = probe("compile", || {
        compile_outputs(model.as_ir(), &fund::OUTPUTS).unwrap()
    });
    let prepared = probe("prepare", || {
        PreparedModel::prepare(
            &expression,
            &BytecodeBackend {
                instruction_limit: 1024,
            },
            Target {
                max_lanes: 1.try_into().unwrap(),
            },
        )
        .unwrap()
    });
    let ledger = ir.ledger.as_ref().unwrap();
    let opening = OpeningBalances::bind(&plan, ledger.currency, ledger.openings()).unwrap();
    let kernel = NumericalBinding {
        model: &prepared,
        instances: &data.instances,
        columns: &data.columns,
        capacity: 1,
    };
    let context = probe("context", || {
        ReplayContext::new(REV, &opening, Some(kernel)).unwrap()
    });
    probe("start", || context.start(1, RECORD).unwrap());
    probe("short_pair", || {
        let mut a = context.start(1, RECORD + 32).unwrap();
        let mut b = context.start(2, RECORD + 32).unwrap();
        advance(&mut a, 1, 0);
        advance(&mut b, 1, 1);
        assert!(evidence(&a, &b, true).is_some());
    });
    for n in [0, 1000, 10_000, 100_000] {
        branches(context, n, 1);
        compare(context, n, 1, 1);
    }
    for k in [4, 16] {
        branches(context, 10_000, k);
    }
    for change in [0, 1, 500, 1000] {
        compare(context, 10_000, 1000, change);
    }
    let changed = OpeningBalances::bind(
        &plan,
        ledger.currency,
        ledger
            .openings()
            .map(|(id, n)| (id, if id == scenario::BUYER { 0 } else { n })),
    )
    .unwrap();
    let moved = compile_settlement(&make(2)).unwrap();
    let later = OpeningBalances::bind(&moved, ledger.currency, ledger.openings()).unwrap();
    let wide = ReplayContext::new(
        REV,
        &opening,
        Some(NumericalBinding {
            capacity: 65536,
            ..kernel
        }),
    )
    .unwrap();
    let lots = compile_outputs(model.as_ir(), &fund::OUTPUTS[1..2]).unwrap();
    let selected = PreparedModel::prepare(
        &lots,
        &BytecodeBackend {
            instruction_limit: 1024,
        },
        Target {
            max_lanes: 1.try_into().unwrap(),
        },
    )
    .unwrap();
    controls(
        context,
        ReplayContext::new(REV, &changed, Some(kernel)).unwrap(),
        ReplayContext::new(ReplayRevision { data: 2, ..REV }, &opening, Some(kernel)).unwrap(),
        wide,
        ReplayContext::new(REV, &later, Some(kernel)).unwrap(),
        ReplayContext::new(
            REV,
            &opening,
            Some(NumericalBinding {
                model: &selected,
                ..kernel
            }),
        )
        .unwrap(),
    );
    println!("capacity=65536");
    branches(wide, 0, 1);
    branches(wide, 1000, 1);
}
