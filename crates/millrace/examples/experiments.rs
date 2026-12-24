#[path = "rebalance/fund.rs"]
mod fund;
#[path = "rebalance/mandate.rs"]
mod mandate;
#[path = "rebalance/research.rs"]
mod research;
#[path = "rebalance/threshold.rs"]
mod threshold;

#[path = "rebalance/population.rs"]
mod population;

use millrace::{
    AssumptionId, AssumptionRef, BytecodeBackend, Diagnostic, ExperimentDesign, Observable,
    PreparedModel, ScalarValue, Target, analyze_supports, compile_outputs, derive_threshold,
    validate_experiment, validate_outputs,
};
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let model = research::build()?;
    let q = threshold::query();
    let fixed = threshold::background(10_000_000, 2500);
    let selection = validate_outputs(model.as_ir(), &[q.root])?;
    let proof = derive_threshold(&selection, q, &fixed, 128).map_err(|e| format!("{e:?}"))?;
    let report = analyze_supports(proof, research::domain(&[1, 2]), research::BUDGET)
        .map_err(|e| format!("{e:?}"))?;
    let plan = compile_outputs(model.as_ir(), &fund::OUTPUTS)?;
    let vm = BytecodeBackend {
        instruction_limit: 1024,
    };
    let prepared = PreparedModel::prepare(
        &plan,
        &vm,
        Target {
            max_lanes: 1.try_into()?,
        },
    )
    .map_err(|e| format!("{e:?}"))?;
    let reference = |input: millrace::InputId| AssumptionRef {
        id: AssumptionId(input.0),
        revision: 1,
    };
    for (input, value, target) in [
        (fund::LOT_SIZE, ScalarValue::Integer(2), fund::OUTPUTS[0]),
        (fund::LOT_SIZE, ScalarValue::Integer(2), fund::OUTPUTS[1]),
        (fund::OPEN, ScalarValue::Boolean(false), fund::OUTPUTS[1]),
    ] {
        let design = ExperimentDesign {
            change: reference(input),
            replacement: value,
            target: Observable::Value(target),
            held_fixed: &[reference(fund::WEALTH), reference(fund::PRICE)],
        };
        let checked = validate_experiment(&plan, design).map_err(|e| format!("{e:?}"))?;
        if let Some(w) = checked.warning() {
            println!(
                "{} Warning. Premise {} has no dependency path to adjustment before rounding (output {}). Both decisions will run.",
                w.code().id(),
                w.change.id.0,
                target.0
            );
        }
        let data = population::read(include_str!("../../../docs/fixtures/rebalance.csv"))?;
        let mut pair = checked
            .start(&prepared, &report, data.instances, data.columns)
            .map_err(|e| format!("{e:?}"))?;
        for label in ["open", "two_lots"] {
            let row = data.labels.iter().position(|&s| s == label).unwrap();
            let trial = pair.run(row).map_err(|e| format!("{e:?}"))?;
            let comparison = &trial.comparison;
            println!(
                "{label}, premise {}@{} changed from {:?} to {:?}. First downstream difference {:?}.",
                design.change.id.0,
                design.change.revision,
                comparison.premise[0].value,
                comparison.premise[1].value,
                comparison.first_effect
            );
            for (root, name) in
                fund::OUTPUTS
                    .into_iter()
                    .zip(["adjustment (öre)", "lots", "shares"])
            {
                let values = comparison.observe(Observable::Value(root)).unwrap();
                println!("  {name} {values:?}");
            }
            println!(
                "  Derived submission predictions {:?} from {} steps.",
                trial
                    .cases
                    .map(|case| report.region(case).unwrap().prediction),
                report.proof().steps().len()
            );
        }
    }
    Ok(())
}
