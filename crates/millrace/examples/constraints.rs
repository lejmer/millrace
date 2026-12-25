//! A stale candidate prevents analysis of the query. The original model still runs.
#[path = "rebalance/fund.rs"]
mod fund;

use std::error::Error;

use millrace::{
    AssumptionCategory, AssumptionContentIr, AssumptionId, AssumptionIr, AssumptionRef, ConstraintIr, ConstraintRole,
    ConstraintUseIr, Diagnostic, ModelIr, OperandIr, PredicateIr, analyze_constraints, compile_output,
};

const OPEN: AssumptionRef = AssumptionRef { id: AssumptionId(100), revision: 2 };

fn scenario(revision: u32) -> Result<ModelIr, Box<dyn Error>> {
    let mut model = fund::build_model()?;

    model.declare_assumption(AssumptionIr {
        reference: OPEN,
        name: "venue.B.permits_submission".into(),
        category: AssumptionCategory::Scenario,
        statement: "Venue B accepts orders".into(),
        scope: "Submitted lots".into(),
        origin: file!().into(),
        rationale: "Test whether venue access is needed for the first lot".into(),
        content: AssumptionContentIr::Constraint(ConstraintIr {
            guard: None,
            predicate: PredicateIr::Holds(OperandIr::Input(fund::OPEN)),
        }),
    })?;

    model.attach_constraint(ConstraintUseIr {
        root: fund::OUTPUTS[1],
        reference: AssumptionRef { revision, ..OPEN },
        role: ConstraintRole::Candidate,
    })?;

    Ok(model.into_ir())
}

fn main() -> Result<(), Box<dyn Error>> {
    let lots = fund::OUTPUTS[1];
    let stale = scenario(1)?;
    let error = analyze_constraints(&stale, &[lots]).err().ok_or("expected stale reference")?;

    let message = millrace_messages::render_compile(&error, millrace_messages::Locale::default());

    println!("{} {:?}. {message}", error.code().id(), error.outcome());

    let original = compile_output(&stale, lots)?;
    let current = scenario(OPEN.revision)?;
    let selected = analyze_constraints(&current, &[lots])?;
    let usage = selected.constraints()[0].usage;
    let declaration = current.assumptions.get(usage.reference.id).unwrap();

    println!(
        "After selecting revision {}, {} is a {:?} for output {}. Applicability is {:?}.",
        usage.reference.revision,
        declaration.name,
        usage.role,
        usage.root.0,
        selected.applicability(0).unwrap()
    );

    assert_eq!(original, compile_output(&current, lots)?);
    println!("The candidate does not change the execution plan or establish venue access.");

    Ok(())
}
