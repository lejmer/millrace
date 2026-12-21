//! Inspect the reusable plan. Numerical evaluation starts with M1.3.

mod fund;

use std::error::Error;

use millrace::{OperandIr, analyze_values, lower_to_execution_plan, validate_outputs};

fn main() -> Result<(), Box<dyn Error>> {
    let model = fund::build_model()?;
    let selection = validate_outputs(model.as_ir(), &fund::OUTPUTS)?;
    let facts = analyze_values(&selection);
    let cost = facts.get(OperandIr::Expression(fund::COST)).unwrap();
    println!("Lot cost on valid inputs: {cost:?}");
    for operand in facts.direct_operands(fund::COST).unwrap() {
        println!("  {operand:?}");
    }
    let plan = lower_to_execution_plan(&selection);
    println!("Inputs");
    for (slot, input) in plan.inputs().iter().enumerate() {
        let premise = model
            .as_ir()
            .assumptions
            .get(input.assumption.unwrap().id)
            .unwrap();
        println!(
            "  {slot}  {} {:?}  {:?}  {:?}",
            premise.name, premise.reference, input.binding.source, input.binding.ty
        );
        println!(
            "     {:?}  {} ({})",
            premise.category, premise.statement, premise.rationale
        );
    }
    println!("Dependencies (branches are lazy)");
    for (id, step) in plan.steps().iter().enumerate() {
        println!(
            "  {id}  {:?}  {:?} -> {:?}",
            step.source, step.operation, step.ty
        );
    }
    println!("Outputs");
    for (label, output) in ["signed adjustment", "submitted lots", "submitted shares"]
        .into_iter()
        .zip(plan.outputs())
    {
        println!("  {label}  {output:?}");
    }
    Ok(())
}
