//! Save between two batches of the same second and resume in another process.
mod driver;
#[path = "../settlement/scenario.rs"]
mod scenario;
use millrace::{
    BytecodeBackend, Checkpoint, Column, LogicalInstant, NumericalBinding, OpeningBalances,
    PreparedModel, ReplayContext, ReplayRevision, Target, compile_output, compile_settlement,
};
use scenario::{CHECKER, DEADLINE, NOTICE, POLICY, SHORTFALL, Timing};
use std::error::Error;

fn timing() -> Timing {
    Timing {
        settlement: LogicalInstant {
            second: DEADLINE,
            batch: 0,
        },
        check_batch: 1,
        notice: LogicalInstant {
            second: DEADLINE + 120,
            batch: 0,
        },
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [mode, path] = args.as_slice() else {
        return Err("expected save or resume and a checkpoint path".into());
    };
    let saving = mode == "save";
    if !saving && mode != "resume" {
        return Err("unknown mode".into());
    }
    let model = scenario::build(timing())?;
    let plan = compile_settlement(model.as_ir())?;
    let expression = compile_output(model.as_ir(), SHORTFALL)?;
    let ledger = model.as_ir().ledger.as_ref().unwrap();
    let opening = OpeningBalances::bind(&plan, ledger.currency, ledger.openings())?;
    let width = if saving { 1usize } else { 64 };
    let prepared = PreparedModel::prepare(
        &expression,
        &BytecodeBackend {
            instruction_limit: 16,
        },
        Target {
            max_lanes: width.try_into()?,
        },
    )
    .map_err(|error| format!("VM preparation failed {error:?}"))?;
    let context = ReplayContext::new(
        ReplayRevision {
            model: 1,
            calendar: 1,
            data: 1,
        },
        &opening,
        Some(NumericalBinding {
            model: &prepared,
            instances: &[CHECKER],
            columns: &[],
            capacity: 1,
        }),
    )?;
    if saving {
        let mut run = context.start(1, 0)?;
        assert!(driver::step(&mut run)?);
        let snapshot = run.checkpoint();
        snapshot.save(path)?;
        println!(
            "Saved after payment with {} pending deliveries in {} bytes",
            run.settlement().pending(),
            snapshot.as_bytes().len()
        );
        return Ok(());
    }

    let snapshot = Checkpoint::load(path, 4096)?;
    let parent = context.restore(&snapshot, 0)?;
    let point = parent.branch_point();
    let mut run = point.branch(3, 512)?;
    let mut sibling = point.branch(4, 512)?;
    let mut notices = 0;
    while driver::step(&mut run)? {
        let batch = run.settlement().latest().unwrap();
        notices += batch.inbox(POLICY, NOTICE).len();
        println!(
            "Resumed commit {} at {:?}",
            batch.sequence(),
            batch.instant()
        );
    }
    // The host can inspect continuations without repeating the shared prefix.
    while driver::step(&mut sibling)? {}
    assert_eq!(point.first_divergence(&run, &sibling)?, None);
    let mut uninterrupted = context.start(2, 512)?;
    while driver::step(&mut uninterrupted)? {}
    assert_eq!(uninterrupted.first_divergence(&run)?, None);
    let Some(Column::Integer([gap])) = run
        .simulation()
        .unwrap()
        .latest()
        .unwrap()
        .column(SHORTFALL)
    else {
        unreachable!()
    };
    assert_eq!(*gap, scenario::evaluate(timing())?.shortfall_ore);
    println!("Exact replay, shortfall {gap} minor units, {notices} new policy notices");
    Ok(())
}
