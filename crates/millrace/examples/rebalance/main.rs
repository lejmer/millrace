//! Evaluate a population of fund decisions in one logical batch.

mod explain;
mod fund;
mod mandate;
mod population;
mod report;

use std::error::Error;
use std::num::NonZeroUsize;

use millrace_bytecode_emitter::emit_bytecode;
use millrace_bytecode_verifier::verify_bytecode;

use millrace::{
    BytecodeBackend, Column, OperandIr, PreparedModel, RESULT_VERSION, Selection, Target,
    analyze_values, lower_to_execution_plan, project_results, validate_outputs,
};

fn main() -> Result<(), Box<dyn Error>> {
    let mut inspect = false;
    let mut input = None;
    let mut position = None;
    let mut compare_lot = None;
    let mut json = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bytecode" => inspect = true,
            "--explain" => {
                position = Some(
                    args.next()
                        .ok_or("missing zero-based position")?
                        .parse::<usize>()?,
                )
            }
            "--json" => json = true,
            "--compare-lot" => {
                compare_lot = Some(
                    args.next()
                        .ok_or("missing shares per lot")?
                        .parse::<i64>()?,
                )
            }
            "--input" => {
                input = Some(std::fs::read_to_string(
                    args.next().ok_or("missing input path")?,
                )?)
            }
            _ => return Err(format!("unknown argument {arg}").into()),
        }
    }
    if compare_lot.is_some() && (inspect || position.is_some() || json) {
        return Err("--compare-lot takes a size and optionally --input PATH".into());
    }
    if json && (position.is_none() || inspect) {
        return Err(
            "--json requires --explain POSITION and is incompatible with --bytecode".into(),
        );
    }
    let csv = input
        .as_deref()
        .unwrap_or(include_str!("../../../../docs/fixtures/rebalance.csv"));
    let population = population::read(csv)?;
    let count = population.instances.len();
    let mut model = fund::build_model()?;
    mandate::attach(&mut model, false)?;
    let selection = validate_outputs(model.as_ir(), &fund::OUTPUTS)?;
    let plan = lower_to_execution_plan(&selection);
    if inspect {
        let facts = analyze_values(&selection);
        let cost = facts.get(OperandIr::Expression(fund::COST)).unwrap();
        println!("Lot cost on valid inputs: {cost:?}");
        for operand in facts.direct_operands(fund::COST).unwrap() {
            println!("  {operand:?}");
        }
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
    }
    // Four lanes deliberately exercise a partial final block in the fixture.
    let width = NonZeroUsize::new(4).unwrap();
    let backend = BytecodeBackend {
        instruction_limit: 1024,
    };
    let prepared = PreparedModel::prepare(&plan, &backend, Target { max_lanes: width })
        .map_err(|error| format!("preparation failed {error:?}"))?;
    let mut run = prepared
        .start(population.instances, population.columns, count)
        .map_err(|error| format!("binding failed {error:?}"))?;
    if let Err(error) = run.activate(Selection::Dense { start: 0, count }) {
        return Err(report::describe(&run, error).into());
    }
    let results =
        project_results(&run, RESULT_VERSION).map_err(|e| format!("projection failed {e:?}"))?;
    if let Some(size) = compare_lot {
        return explain::compare_lot(&results, csv, size, &backend);
    }
    let decision = position
        .map(|pos| results.explain(pos))
        .transpose()
        .map_err(|e| format!("explanation failed {e:?}"))?;
    if json {
        use std::io::Write;
        let mut out = std::io::BufWriter::new(std::io::stdout().lock());
        decision
            .as_ref()
            .expect("position required for JSON")
            .write_json(&mut out)?;
        writeln!(out)?;
        out.flush()?;
        return Ok(());
    }
    let batch = run.latest().expect("successful activation");
    let Some(Column::Boolean(open)) = batch.input(millrace::ColumnId(fund::OPEN.0)) else {
        return Err("missing venue guard".into());
    };
    let [adjustment, lots, shares] = fund::OUTPUTS.map(|root| batch.column(root));
    let (
        Some(Column::Rational(adjustment)),
        Some(Column::Integer(lots)),
        Some(Column::Integer(shares)),
    ) = (adjustment, lots, shares)
    else {
        return Err("unexpected fund outputs".into());
    };
    println!(
        "Batch {}   {count} decisions   {width} lanes per block",
        batch.sequence()
    );
    println!("instance  case                 adjustment (ore)   lots   shares   decision");
    for (i, id) in batch.instances().iter().enumerate() {
        let amount = adjustment[i];
        let exact = if amount.denominator() == 1 {
            amount.numerator().to_string()
        } else {
            format!("{}/{}", amount.numerator(), amount.denominator())
        };
        let decision = if !open[i] {
            "venue closed"
        } else if lots[i] == 0 {
            "open, no submission"
        } else {
            "open, buy request"
        };
        println!(
            "{:>8}  {:<22} {:>15} {:>6} {:>8}   {decision}",
            id.0, population.labels[i], exact, lots[i], shares[i]
        );
    }

    if let Some(decision) = decision {
        explain::show(&decision, &model.as_ir().assumptions);
    }
    if !inspect {
        return Ok(());
    }
    // Inspection has its own tables. The backend's executable stays private.
    let verified = verify_bytecode(emit_bytecode(&plan, backend.instruction_limit)?)?;
    let program = verified.program();
    println!(
        "Verified bytecode ({} instructions, maximum branch depth {})",
        program.instructions().len(),
        verified.max_branch_depth()
    );
    println!("  {:?}", program.registers());

    let bytes = program
        .registers()
        .payload_bytes(width)
        .ok_or("register size overflow")?;
    println!("  {bytes} register bytes at {width} lanes");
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
    Ok(())
}
