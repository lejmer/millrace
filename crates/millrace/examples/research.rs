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
    AssumptionId, AssumptionRef, Audience, BindingSource, BytecodeBackend, ColumnData, ColumnId,
    ExperimentDesign, Observable, Observation, PreparedModel, Rational, ResearchScope,
    ResearchSession, ScalarValue, Selection, Target, analyze_supports, compile_outputs,
    derive_threshold, validate_experiment, validate_outputs,
};
use std::error::Error;
use std::io::{BufWriter, Write};

const CSV: &str = include_str!("../../../docs/fixtures/rebalance.csv");

fn main() -> Result<(), Box<dyn Error>> {
    let mut out = BufWriter::new(std::io::stdout().lock());
    let session = |model_revision, experiment| {
        ResearchSession::new(ResearchScope {
            audience: Audience::PrivilegedResearch,
            model_revision,
            experiment,
        })
    };
    let mut emit = |host: &ResearchSession,
                    record: &millrace::ResearchEnvelope<'_, '_, '_, '_>|
     -> std::io::Result<()> {
        host.write_json(record, &mut out)?;
        writeln!(out)
    };
    let ratio = |numerator| ScalarValue::Ratio {
        numerator,
        denominator: 100,
    };
    let assignments = [(fund::WEIGHT_A, ratio(80)), (fund::WEIGHT_B, ratio(50))];
    let mut invalid = fund::build_with_sources(
        BindingSource::Column(ColumnId(fund::LOT_SIZE.0)),
        1,
        Some((2, assignments.map(|x| x.1))),
    )?;
    mandate::attach(&mut invalid, false)?;
    let host = session(2, 1);
    let inputs = assignments.map(|x| x.0);
    let attempt = millrace::compile_research(&host, invalid.as_ir(), &fund::OUTPUTS, &inputs)?;
    emit(&host, &attempt.evidence.ok_or("expected rejection")?)?;

    let model = research::build()?;
    let plan = compile_outputs(model.as_ir(), &fund::OUTPUTS)?;
    let vm = BytecodeBackend {
        instruction_limit: 1024,
    };
    let prepared = PreparedModel::prepare(
        &plan,
        &vm,
        Target {
            max_lanes: 2.try_into()?,
        },
    )
    .map_err(|e| format!("{e:?}"))?;
    let mut invalid = population::read(CSV)?;
    for (input, value) in assignments {
        let ScalarValue::Ratio {
            numerator,
            denominator,
        } = value
        else {
            unreachable!()
        };
        let Some((_, ColumnData::Rational(col))) = invalid
            .columns
            .iter_mut()
            .find(|x| x.0 == ColumnId(input.0))
        else {
            unreachable!()
        };
        col[2] = Rational::new(numerator, denominator).unwrap();
    }
    let mut run = prepared
        .start(invalid.instances, invalid.columns, 3)
        .map_err(|e| format!("{e:?}"))?;
    let host = session(1, 2);
    let attempt = millrace::activate_research(
        &host,
        &mut run,
        Selection::Dense { start: 0, count: 3 },
        &inputs,
    )?;
    assert!(run.latest().is_none());
    emit(
        &host,
        &attempt.evidence.ok_or("expected aborted activation")?,
    )?;
    drop(run);

    let q = threshold::query();
    let fixed = threshold::background(10_000_000, 2500);
    let selection = validate_outputs(model.as_ir(), &[q.root])?;
    let derive =
        |limit| derive_threshold(&selection, q, &fixed, limit).map_err(|e| format!("{e:?}"));
    let host = session(1, 3);
    emit(&host, &millrace::capture_open(&host, &derive(2)?)?)?;
    let report = analyze_supports(derive(128)?, research::domain(&[1, 2]), research::BUDGET)
        .map_err(|e| format!("{e:?}"))?;
    let host = session(1, 4);
    emit(
        &host,
        &millrace::capture_observation(&host, &report, Observation::default())?,
    )?;
    for (i, target) in fund::OUTPUTS[..2].iter().enumerate() {
        let data = population::read(CSV)?;
        let row = data.labels.iter().position(|&s| s == "open").unwrap();
        let change = AssumptionRef {
            id: AssumptionId(fund::LOT_SIZE.0),
            revision: 1,
        };
        let spec = ExperimentDesign {
            change,
            replacement: ScalarValue::Integer(2),
            target: Observable::Value(*target),
            held_fixed: &[],
        };
        let checked = validate_experiment(&plan, spec).map_err(|e| format!("{e:?}"))?;
        let mut pair = checked
            .start(&prepared, &report, data.instances, data.columns)
            .map_err(|e| format!("{e:?}"))?;
        let host = session(1, 5 + i as u64);
        let mut scratch = millrace::ComparisonScratch::default();
        let record = pair
            .run_recorded(&host, row, &mut scratch)
            .map_err(|e| format!("{e:?}"))?;
        emit(&host, &record)?;
    }
    out.flush()?;
    Ok(())
}
