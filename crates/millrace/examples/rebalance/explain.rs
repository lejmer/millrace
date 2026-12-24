use super::fund;
use millrace::{AssumptionCatalogue, Decision, OperandIr, RealisedOperation, ScalarValue};

fn exact(value: ScalarValue) -> String {
    match value {
        ScalarValue::Integer(n) => n.to_string(),
        ScalarValue::Boolean(b) => b.to_string(),
        ScalarValue::Ratio {
            numerator,
            denominator: 1,
        } => numerator.to_string(),
        ScalarValue::Ratio {
            numerator,
            denominator,
        } => format!("{numerator}/{denominator}"),
    }
}

pub(super) fn show(decision: &Decision, assumptions: &AssumptionCatalogue) {
    println!(
        "\nResult v{} · batch {} · position {} · instance {}",
        decision.version, decision.sequence, decision.position, decision.instance.0
    );
    println!("Effective assumptions used in this decision");
    for read in &decision.inputs {
        let reference = read.assumption.expect("fund inputs have premises");
        let entry = assumptions.get(reference.id).expect("fund premise");
        assert_eq!(entry.reference, reference);
        println!(
            "  input {}  {}@{} = {}  ({})",
            read.input.0,
            entry.name,
            reference.revision,
            exact(read.value),
            entry.statement
        );
    }
    println!("Calculation in öre and whole lots");
    for step in &decision.steps {
        let value = exact(step.value);
        if step.expression == fund::ADJUSTMENT {
            println!("  Desired adjustment = {value} öre");
        }
        match step.operation {
            RealisedOperation::Branch {
                taken, selected, ..
            } => {
                let reason = if taken {
                    "venue open, use whole lots"
                } else {
                    "venue closed, skip the purchase calculation"
                };
                let source = match selected {
                    OperandIr::Expression(id) => format!("expression {}", id.0),
                    OperandIr::Input(id) => format!("input {}", id.0),
                };
                println!("  {reason} ({source})");
            }
            RealisedOperation::Floor(_) => println!("  Whole lots after rounding down = {value}"),
            RealisedOperation::Binary {
                op: millrace::BinaryOperator::Divide,
                ..
            } => println!("  Affordable lots = {value}"),
            _ if step.expression == fund::COST => println!("  Cost per lot = {value} öre"),
            _ => {}
        }
    }
    for (output, label) in
        decision
            .outputs
            .iter()
            .zip(["adjustment (öre)", "submitted lots", "submitted shares"])
    {
        println!(
            "  root {} ← expression {}  {label} = {}",
            output.root.0,
            output.expression.0,
            exact(output.value)
        );
    }
}

pub(super) fn compare_lot(
    baseline: &millrace::ResultProjection<'_>,
    csv: &str,
    size: i64,
    backend: &millrace::BytecodeBackend,
) -> Result<(), Box<dyn std::error::Error>> {
    use millrace::{
        AssumptionId, BindingSource, ColumnId, Observable, PreparedModel, RESULT_VERSION,
        Selection, Target, compile_outputs, project_results,
    };
    // Keep the original instance identities, replacing the institutional
    // rule with a fixed revision for every fund.
    let mut model = fund::build_with_lot(BindingSource::Fixed(ScalarValue::Integer(size)), 2)?;
    super::mandate::attach(&mut model, false)?;
    let plan = compile_outputs(model.as_ir(), &fund::OUTPUTS)?;
    let prepared = PreparedModel::prepare(
        &plan,
        backend,
        Target {
            max_lanes: 4.try_into()?,
        },
    )
    .map_err(|e| format!("preparation failed {e:?}"))?;
    let data = super::population::read(csv)?;
    let count = data.instances.len();
    let columns = data
        .columns
        .into_iter()
        .filter(|(id, _)| *id != ColumnId(fund::LOT_SIZE.0));
    let mut run = prepared
        .start(data.instances, columns, count)
        .map_err(|e| format!("binding failed {e:?}"))?;
    run.activate(Selection::Dense { start: 0, count })
        .map_err(|e| format!("activation failed {e:?}"))?;
    let revised =
        project_results(&run, RESULT_VERSION).map_err(|e| format!("projection failed {e:?}"))?;
    let premise = AssumptionId(fund::LOT_SIZE.0);
    for (i, label) in data.labels.iter().enumerate() {
        let pair = baseline
            .compare(&revised, i, premise)
            .map_err(|e| format!("comparison failed {e:?}"))?;
        let [before, after] = pair.premise;
        println!(
            "{label}  premise {}@{} → {}@{}  shares per lot {} → {}",
            before.reference.id.0,
            before.reference.revision,
            after.reference.id.0,
            after.reference.revision,
            exact(before.value),
            exact(after.value)
        );
        if let Some(id) = pair.first_effect {
            let value =
                |d: &Decision| exact(d.steps.iter().find(|s| s.expression == id).unwrap().value);
            let name = if id == fund::COST {
                "cost per lot in öre"
            } else {
                "value"
            };
            println!(
                "  First change at expression {} ({name})  {} → {}",
                id.0,
                value(&pair.left),
                value(&pair.right)
            );
        } else {
            println!("  No changed computation");
        }
        if pair.left.steps.iter().any(|s| {
            s.expression == fund::LOTS
                && matches!(s.operation, RealisedOperation::Branch { taken: false, .. })
        }) {
            println!("  Venue closed in both runs. The purchase and rounding branch was skipped.");
        }
        let [adjustment, lots, shares] = fund::OUTPUTS;
        for (name, query) in [
            ("Adjustment in öre", Observable::Value(adjustment)),
            ("Lots", Observable::Value(lots)),
            ("Shares", Observable::Value(shares)),
            ("Order present", Observable::Positive(lots)),
        ] {
            let [a, b] = pair.observe(query).expect("declared fund output");
            println!("  {name}  {} → {}", exact(a), exact(b));
        }
    }
    Ok(())
}
