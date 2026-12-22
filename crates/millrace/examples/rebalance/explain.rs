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
