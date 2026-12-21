//! Inspect the reusable plan. Numerical evaluation starts with M1.3.

mod fund;

use std::error::Error;

use millrace::{Operand, analyze, analyze_values, lower};

fn main() -> Result<(), Box<dyn Error>> {
    let model = fund::model()?;
    let checked = analyze(model.ir(), &fund::OUTPUTS)?;
    let facts = analyze_values(&checked);
    let cost = facts.get(Operand::Expression(fund::COST)).unwrap();
    println!("Lot cost on valid inputs: {cost:?}");
    for operand in facts.premises(fund::COST).unwrap() {
        println!("  {operand:?}");
    }
    let plan = lower(&checked);
    println!("Inputs");
    for (slot, input) in plan.inputs().iter().enumerate() {
        let premise = model
            .ir()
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
