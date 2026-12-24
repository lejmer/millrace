#[path = "../examples/rebalance/fund.rs"]
mod fund;
#[path = "../examples/rebalance/mandate.rs"]
mod mandate;
#[path = "../examples/rebalance/research.rs"]
mod research;
#[path = "../examples/rebalance/threshold.rs"]
mod threshold;

#[path = "../examples/rebalance/population.rs"]
mod population;

#[path = "common/measure.rs"]
mod timing;
use millrace::{
    AssumptionId, AssumptionRef, BytecodeBackend, ExperimentDesign, Observable, PreparedModel,
    ScalarValue, Target, analyze_supports, compile_outputs, derive_threshold, validate_experiment,
    validate_outputs,
};
use timing::measure;

fn main() {
    let model = research::build().unwrap();
    let q = threshold::query();
    let fixed = threshold::background(10_000_000, 2500);
    let selection = validate_outputs(model.as_ir(), &[q.root]).unwrap();
    let report = analyze_supports(
        derive_threshold(&selection, q, &fixed, 128).unwrap(),
        research::domain(&[1, 2]),
        research::BUDGET,
    )
    .unwrap();
    let plan = compile_outputs(model.as_ir(), &fund::OUTPUTS).unwrap();
    let vm = BytecodeBackend {
        instruction_limit: 1024,
    };
    let prepared = PreparedModel::prepare(
        &plan,
        &vm,
        Target {
            max_lanes: 1.try_into().unwrap(),
        },
    )
    .unwrap();
    let data = population::read(include_str!("../../../docs/fixtures/rebalance.csv")).unwrap();
    let row = data.labels.iter().position(|&s| s == "open").unwrap();
    for (input, replacement, target, effect) in [
        (
            fund::LOT_SIZE,
            ScalarValue::Integer(2),
            fund::OUTPUTS[0],
            fund::COST,
        ),
        (
            fund::LOT_SIZE,
            ScalarValue::Integer(2),
            fund::OUTPUTS[1],
            fund::COST,
        ),
        (
            fund::OPEN,
            ScalarValue::Boolean(false),
            fund::OUTPUTS[1],
            fund::LOTS,
        ),
    ] {
        println!("input={} target={}", input.0, target.0);
        let change = AssumptionRef {
            id: AssumptionId(input.0),
            revision: 1,
        };
        let design = ExperimentDesign {
            change,
            replacement,
            target: Observable::Value(target),
            held_fixed: &[],
        };
        let checked = measure("validate", false, || {
            validate_experiment(&plan, design).unwrap()
        });
        println!("warning={}", checked.warning().is_some());
        let mut pair = measure("start", false, || {
            validate_experiment(&plan, design)
                .unwrap()
                .start(
                    &prepared,
                    &report,
                    data.instances.clone(),
                    data.columns.clone(),
                )
                .unwrap()
        });
        let mut scratch = millrace::ComparisonScratch::default();
        let scope = millrace::ResearchScope {
            audience: millrace::Audience::PrivilegedResearch,
            model_revision: 1,
            experiment: 1,
        };
        let mut bytes = Vec::new();
        let proof = derive_threshold(&selection, q, &fixed, 2).unwrap();
        let open_host = millrace::ResearchSession::new(scope);
        let open = millrace::capture_open(&open_host, &proof).unwrap();
        let host = millrace::ResearchSession::new(millrace::ResearchScope {
            experiment: 2,
            ..scope
        });
        let region = stats_alloc::Region::new(timing::ALLOCATOR);
        let record = pair.run_recorded(&host, row, &mut scratch).unwrap();
        let stats = region.change();
        println!(
            "capture calls={} grow={} requested={} retained={}",
            stats.allocations,
            stats.reallocations,
            stats.bytes_allocated,
            stats.bytes_allocated - stats.bytes_deallocated
        );
        open_host.write_json(&open, &mut bytes).unwrap();
        println!("open_bytes={}", bytes.len());
        measure("open_export", true, || {
            bytes.clear();
            open_host.write_json(&open, &mut bytes).unwrap();
            std::hint::black_box(&bytes);
        });
        bytes.clear();
        host.write_json(&record, &mut bytes).unwrap();
        println!("record_bytes={}", bytes.len());
        measure("export", true, || {
            bytes.clear();
            host.write_json(&record, &mut bytes).unwrap();
            std::hint::black_box(&bytes);
        });

        for count in [1, 16, 128] {
            println!("pairs={count}");
            measure("borrowed", true, || {
                for _ in 0..count {
                    let trial = std::hint::black_box(pair.run_in(row, &mut scratch).unwrap());
                    assert_eq!(trial.comparison.first_effect, Some(effect));
                }
            });
            measure("activate_compare", false, || {
                for _ in 0..count {
                    let trial = std::hint::black_box(pair.run(row).unwrap());
                    assert_eq!(trial.comparison.first_effect, Some(effect));
                }
            });
        }
        let release = stats_alloc::Region::new(timing::ALLOCATOR);
        drop(scratch);
        assert_eq!(
            release.change().bytes_deallocated,
            stats.bytes_allocated - stats.bytes_deallocated
        );
    }
}
