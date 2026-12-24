//! Paired fund runs on identical rows, before and after attaching the mandate.
#[path = "../examples/rebalance/fund.rs"]
mod fund;
#[path = "../examples/rebalance/mandate.rs"]
mod mandate;
#[path = "../examples/rebalance/population.rs"]
mod population;

use millrace::{
    ActivationError, BindingSource, BytecodeBackend, ColumnId, Destination, EvalError,
    PreparedModel, Rational, ScalarValue, Selection, Target, compile_outputs,
};
#[path = "common/measure.rs"]
mod timing;
use stats_alloc::Region;
use std::hint::black_box;
use timing::{ALLOCATOR, measure};

fn main() {
    const ROWS: usize = 1025;
    let fixture = include_str!("../../../docs/fixtures/rebalance.csv");
    let csv = fixture
        .lines()
        .take(1)
        .chain(fixture.lines().skip(1).cycle().take(ROWS))
        .collect::<Vec<_>>()
        .join("\n");
    let rows = std::array::from_fn::<_, 17, _>(|i| ROWS - 1 - 61 * i);
    let dense = Selection::Dense {
        start: 0,
        count: ROWS,
    };
    let backend = BytecodeBackend {
        instruction_limit: 1024,
    };
    let target = Target {
        max_lanes: 64.try_into().unwrap(),
    };
    for checked in [false, true] {
        let mut model = fund::build_model().unwrap();
        if checked {
            mandate::attach(&mut model, false).unwrap();
        }
        println!("checked={checked}");
        let plan = measure("compile", false, || {
            compile_outputs(black_box(model.as_ir()), &fund::OUTPUTS).unwrap()
        });
        let prepared = measure("prepare", false, || {
            PreparedModel::prepare(&plan, &backend, target).unwrap()
        });
        println!("scratch={}", prepared.scratch_layout().bytes);
        let data = population::read(&csv).unwrap();
        assert_eq!(data.labels.len(), ROWS);
        let region = Region::new(ALLOCATOR);
        let mut run = prepared.start(data.instances, data.columns, ROWS).unwrap();
        let stats = region.change();
        println!(
            "start requested={} net={}",
            stats.bytes_allocated,
            stats.bytes_allocated as isize - stats.bytes_deallocated as isize
        );
        measure("sparse", true, || {
            run.activate(Selection::Sparse(&rows)).unwrap().sequence()
        });
        measure("dense", true, || run.activate(dense).unwrap().sequence());
        assert_eq!(run.latest().unwrap().sequence(), 2002);
        if checked {
            let set = |run: &mut millrace::Simulation<'_>, value| {
                let Some(Destination::Rational(col)) = run.input_mut(ColumnId(fund::WEIGHT_B.0))
                else {
                    unreachable!()
                };
                std::mem::replace(&mut col[ROWS - 1], value)
            };
            let old = set(&mut run, Rational::from(2));
            let error = measure("abort", true, || run.activate(dense).err().unwrap());
            assert!(
                matches!(error,ActivationError::Evaluation(EvalError::Requirement{row,..}) if row==ROWS-1)
            );
            assert_eq!(run.latest().unwrap().sequence(), 2002);
            set(&mut run, old);
            measure("retry", true, || run.activate(dense).unwrap().sequence());
            assert_eq!(run.latest().unwrap().sequence(), 3003);
        }
    }
    for b in [20, 50] {
        let ratio = |numerator| ScalarValue::Ratio {
            numerator,
            denominator: 100,
        };
        let mut model = fund::build_with_sources(
            BindingSource::Column(ColumnId(6)),
            1,
            Some((2, [ratio(80), ratio(b)])),
        )
        .unwrap();
        mandate::attach(&mut model, false).unwrap();
        let plan = measure(if b == 20 { "fixed" } else { "reject" }, false, || {
            compile_outputs(black_box(model.as_ir()), &fund::OUTPUTS)
        });
        assert_eq!(plan.is_ok(), b == 20);
    }
}
