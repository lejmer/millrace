//! Inspect the reusable plan and the verified bytecode.

mod fund;

use std::error::Error;
use std::num::NonZeroUsize;

use millrace_bytecode_emitter::emit_bytecode;
use millrace_bytecode_verifier::verify_bytecode;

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
    // Example policy only. The emitter has no implicit instruction limit.
    let verified = verify_bytecode(emit_bytecode(&plan, 1024)?)?;
    let program = verified.program();
    println!(
        "Verified bytecode ({} instructions, maximum branch depth {})",
        program.instructions().len(),
        verified.max_branch_depth()
    );
    println!("  {:?}", program.registers());
    let width = NonZeroUsize::new(256).unwrap();
    let bytes = program
        .registers()
        .payload_bytes(width)
        .ok_or("register size overflow")?;
    println!("  {bytes} register bytes at {width} lanes");
    if std::env::args().any(|arg| arg == "--bytecode") {
        for (pc, (instruction, source)) in program
            .instructions()
            .iter()
            .zip(program.sources())
            .enumerate()
        {
            let expression = plan.steps()[source.step.index()].source;
            let root = plan.outputs()[source.demand.0 as usize].root;
            println!("  {pc:02} {expression:?} {root:?} {instruction:?}");
        }
    }
    Ok(())
}
