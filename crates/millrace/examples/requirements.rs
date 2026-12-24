//! Demonstrate the same mandate at compilation and on a later input row.
#[path = "rebalance/fund.rs"]
mod fund;
#[path = "rebalance/mandate.rs"]
mod mandate;
#[path = "rebalance/population.rs"]
mod population;
#[path = "rebalance/report.rs"]
mod report;

use millrace::{
    BindingSource, BytecodeBackend, ColumnId, CompileError, ConstraintError, Destination,
    Diagnostic, PreparedModel, Rational, ScalarValue, Selection, Target, compile_outputs,
};
use report::percent;
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let ratio = |n| ScalarValue::Ratio {
        numerator: n,
        denominator: 100,
    };
    let fixed = |b, revision, leveraged| -> Result<_, Box<dyn Error>> {
        let weights = [ratio(80), ratio(b)];
        let mut model = fund::build_with_sources(
            BindingSource::Column(ColumnId(fund::LOT_SIZE.0)),
            1,
            Some((revision, weights)),
        )?;
        mandate::attach(&mut model, leveraged)?;
        Ok((weights, compile_outputs(model.as_ir(), &fund::OUTPUTS)))
    };
    let ([a, b], bad) = fixed(50, 2, false)?;
    let error = bad.unwrap_err();
    let CompileError::Constraint {
        root,
        reference,
        reason: ConstraintError::Violation { left, right, .. },
    } = error
    else {
        return Err(error.into());
    };
    println!(
        "{} {:?}. Output {}, premise {}@{}. Fixed weight A {} plus weight B {} gives {}. The limit is {}. No plan was produced.",
        error.code().id(),
        error.outcome(),
        root.0,
        reference.id.0,
        reference.revision,
        percent(a),
        percent(b),
        percent(left),
        percent(right)
    );
    fixed(20, 3, false)?.1?;
    fixed(50, 2, true)?.1?;
    println!(
        "80% + 20% compiles at the boundary. The 130% portfolio compiles when leverage is permitted."
    );

    let mut model = fund::build_model()?;
    mandate::attach(&mut model, false)?;
    let plan = compile_outputs(model.as_ir(), &fund::OUTPUTS)?;
    let backend = BytecodeBackend {
        instruction_limit: 1024,
    };
    let prepared = PreparedModel::prepare(
        &plan,
        &backend,
        Target {
            max_lanes: 2.try_into()?,
        },
    )
    .map_err(|e| format!("{e:?}"))?;
    let data = population::read(include_str!("../../../docs/fixtures/rebalance.csv"))?;
    let mut run = prepared
        .start(data.instances, data.columns, data.labels.len())
        .map_err(|e| format!("{e:?}"))?;
    let batch = Selection::Dense { start: 0, count: 3 };
    run.activate(batch).map_err(|e| format!("{e:?}"))?;
    let set = |run: &mut millrace::Simulation<'_>, id: millrace::InputId, n| {
        let Some(Destination::Rational(values)) = run.input_mut(ColumnId(id.0)) else {
            unreachable!("weight column")
        };
        values[2] = Rational::new(n, 100).unwrap();
    };
    set(&mut run, fund::WEIGHT_A, 80);
    set(&mut run, fund::WEIGHT_B, 50);
    let error = run.activate(batch).err().ok_or("expected rejection")?;
    println!("{}", report::describe(&run, error));
    assert_eq!(run.latest().unwrap().sequence(), 1);
    set(&mut run, fund::WEIGHT_B, 20);
    let corrected = run.activate(batch).map_err(|e| format!("{e:?}"))?;
    assert_eq!(corrected.sequence(), 2);
    println!("Batch 1 stayed intact. Correcting B to 20% published batch 2 exactly once.");
    Ok(())
}
