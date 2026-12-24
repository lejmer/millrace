//! Regression probes for M2 review finding 2.
#[path = "../examples/funding/facility.rs"]
mod facility;
#[path = "../examples/settlement/scenario.rs"]
pub mod scenario;

use facility::{DEBT, build, experiment, shortfall};
use millrace::{
    AccountId, ActivationError, BindingSource, BytecodeBackend, CheckpointError, Column,
    ColumnData, ColumnId, CompileError, Currency, DeliveryId, Difference, EventType, InboxPolicy,
    InputId, InputIr, ModelIr, NumericalBinding, ObservationError, ObservationSource,
    OpeningBalances, PreparedModel, ReplayContext, ReplayRevision, RootId, RunError, ScalarValue,
    Selection, Target, compile_output, compile_outputs, compile_settlement,
};
use scenario::{AMOUNT, BUYER, CASH, CHECKER, DEADLINE, DUE, FUND, POLICY, SHORTFALL};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
const ONE: Selection<'static> = Selection::Dense { start: 0, count: 1 };

#[test]
fn neither_host_variant_can_change_the_deadline() -> Result {
    experiment(&build(120, 1)?, 1, |context| {
        let mut run = context.start(1, 128)?;
        assert!(matches!(
            run.activate(ONE),
            Err(CheckpointError::Activation(ActivationError::InvalidTrigger))
        ));
        assert!(
            run.stage_next(DEADLINE)?
                .unwrap()
                .commit_checked(ONE)
                .is_err()
        );
        assert_eq!(run.settlement().sequence(), 0);
        for _ in 0..2 {
            run.stage_next(DEADLINE)?.unwrap().commit()?;
        }
        let before = run.checkpoint();
        assert_eq!(before.manifest().journal_bytes, 0);
        for id in [CASH, AMOUNT] {
            let column = ColumnId(id.0);
            let forged = ScalarValue::Integer(10000);
            assert!(matches!(
                run.edit(column, 0, forged),
                Err(CheckpointError::InvalidEdit { .. })
            ));
            let mut attempt = run.stage_next(DEADLINE)?.unwrap();
            assert_eq!(attempt.pending().balance(CHECKER, FUND), Some(6000));
            assert!(matches!(
                attempt.edit(column, 0, forged),
                Err(CheckpointError::InvalidEdit { .. })
            ));
        }
        assert!(
            run.stage_next(DEADLINE)?
                .unwrap()
                .commit_checked(Selection::Sparse(&[]))
                .is_err()
        );
        assert_eq!(run.checkpoint().as_bytes(), before.as_bytes());

        let mut limited = context.restore(&before, 11)?;
        assert!(matches!(
            limited.stage_next(DEADLINE)?.unwrap().commit(),
            Err(CheckpointError::Capacity)
        ));
        assert_eq!(limited.checkpoint().as_bytes(), before.as_bytes());
        assert_eq!(limited.settlement().outstanding(DEBT), Some(0));

        // The settlement-only call in the review now includes the check.
        run.stage_next(DEADLINE)?.unwrap().commit()?;
        assert_eq!(shortfall(&run), Some(4000));
        assert_eq!(run.settlement().balance(CHECKER, FUND), Some(10000));
        assert_eq!(run.settlement().outstanding(DEBT), Some(4000));
        let cp = run.checkpoint();
        assert_eq!(cp.manifest().journal_bytes, 12);
        let mut other = context.restore(&before, 12)?;
        other.stage_next(DEADLINE)?.unwrap().commit_checked(ONE)?;
        assert_eq!(other.checkpoint().as_bytes(), cp.as_bytes());
        let restored = context.restore(&cp, 0)?;
        assert!(run.first_divergence(&restored)?.is_none());
        let mut trace = restored.trace()?;
        for _ in 0..2 {
            assert!(trace.next_commit()?.unwrap().plan.is_none());
        }
        let commit = trace.next_commit()?.unwrap();
        let plan = commit.plan.unwrap();
        let check = plan.check().unwrap();
        assert_eq!(check.reader, CHECKER);
        let mail = commit
            .settlement
            .unwrap()
            .inbox(check.reader, check.inbox)
            .next()
            .unwrap();
        assert_eq!(mail.id, DeliveryId(103));
        assert_eq!(mail.available, facility::at(DEADLINE, 1));
        for r in &check.reads {
            let id = plan.inputs()[r.input.index()].id;
            let expected = match r.source {
                ObservationSource::PreBalance(FUND) if id == CASH => 6000,
                ObservationSource::DeliveredMoney if id == AMOUNT => 10000,
                _ => panic!("unexpected origin"),
            };
            assert!(
                matches!(commit.numerical.unwrap().input(r.column),Some(Column::Integer([x])) if *x==expected)
            );
        }
        Ok(())
    })
}

fn failure(ir: &ModelIr) -> ObservationError {
    let CompileError::Observation {
        root: SHORTFALL,
        reason,
    } = compile_output(ir, SHORTFALL).unwrap_err()
    else {
        panic!("expected a diagnostic at the selected root")
    };
    reason
}

fn set_source(ir: &mut ModelIr, id: InputId, source: ObservationSource) {
    ir.checks
        .get_mut(&SHORTFALL)
        .unwrap()
        .inputs
        .insert(id, source);
}

#[test]
fn selected_uses_require_one_authorised_typed_origin() -> Result {
    let mut ir = build(120, 1)?;
    let other = RootId(9);
    ir.roots.insert(other, ir.roots[&SHORTFALL]);
    assert!(matches!(
        compile_outputs(&ir, &[other, SHORTFALL]),
        Err(CompileError::Observation {
            reason: ObservationError::MixedRoots,
            ..
        })
    ));
    let check = ir.checks.get_mut(&SHORTFALL).unwrap();
    check.reader = POLICY;
    assert_eq!(failure(&ir), ObservationError::WrongReader(POLICY));
    assert!(compile_output(&ir, other)?.check().is_none());
    ir.checks.get_mut(&SHORTFALL).unwrap().reader = CHECKER;
    set_source(&mut ir, CASH, ObservationSource::PreBalance(BUYER));
    assert_eq!(
        failure(&ir),
        ObservationError::InvalidBalance {
            input: CASH,
            account: BUYER
        }
    );
    set_source(&mut ir, CASH, ObservationSource::PreBalance(FUND));
    ir.schedule.inboxes.get_mut(&DUE).unwrap().payload = EventType::Money(Currency::EUR);
    assert!(matches!(
        failure(&ir),
        ObservationError::WrongUnit { input: AMOUNT, .. }
    ));
    ir.schedule.inboxes.get_mut(&DUE).unwrap().policy = InboxPolicy::Collect;
    assert_eq!(failure(&ir), ObservationError::InvalidTrigger(DUE));
    let mut ir = build(120, 1)?;
    ir.ledger.as_mut().unwrap().currency = Currency::EUR;
    assert!(matches!(
        failure(&ir),
        ObservationError::WrongUnit { input: CASH, .. }
    ));
    ir.ledger.as_mut().unwrap().currency = Currency::SEK;
    ir.checks.get_mut(&SHORTFALL).unwrap().inputs.remove(&CASH);
    assert_eq!(failure(&ir), ObservationError::MissingOrigin(CASH));
    set_source(&mut ir, InputId(77), ObservationSource::External);
    assert_eq!(
        failure(&ir),
        ObservationError::InvalidDestination(InputId(77))
    );
    let mut ir = build(120, 1)?;
    let InputIr::Direct(binding) = ir.inputs.get_mut(&CASH).unwrap() else {
        unreachable!()
    };
    binding.source = BindingSource::Column(ColumnId(AMOUNT.0));
    assert_eq!(
        failure(&ir),
        ObservationError::AliasedColumn(ColumnId(AMOUNT.0))
    );
    Ok(())
}

#[test]
fn changing_only_the_account_invalidates_equal_values_and_traces() -> Result {
    let account = AccountId(21);
    let make = |source| -> Result<ModelIr> {
        let mut ir = build(120, 1)?;
        let ledger = ir.ledger.as_mut().unwrap();
        ledger.accounts.insert(account, ledger.accounts[&FUND]);
        set_source(&mut ir, CASH, ObservationSource::PreBalance(source));
        Ok(ir)
    };
    experiment(&make(FUND)?, 1, |a| {
        let mut first = a.start(1, 12)?;
        for _ in 0..3 {
            first.stage_next(DEADLINE)?.unwrap().commit()?;
        }
        experiment(&make(account)?, 64, |b| {
            assert!(matches!(
                b.restore(&first.checkpoint(), 0),
                Err(CheckpointError::Incompatible("numerical plan"))
            ));
            let mut second = b.start(1, 12)?;
            for _ in 0..3 {
                second.stage_next(DEADLINE)?.unwrap().commit()?;
            }
            assert_eq!(shortfall(&first), shortfall(&second));
            let change = first.first_divergence(&second)?.unwrap();
            assert_eq!(
                (change.commit, change.difference),
                (3, Difference::Observation)
            );
            Ok(())
        })
    })
}

const REV: ReplayRevision = ReplayRevision {
    model: 1,
    calendar: 1,
    data: 1,
};

fn prepare(plan: &millrace::ExecutionPlan) -> PreparedModel<'_> {
    PreparedModel::prepare(
        plan,
        &BytecodeBackend {
            instruction_limit: 16,
        },
        Target {
            max_lanes: 1.try_into().unwrap(),
        },
    )
    .unwrap()
}

#[test]
fn a_prepared_check_cannot_run_alone_or_with_stale_authority() -> Result {
    let mut ir = build(120, 1)?;
    let expr = compile_output(&ir, SHORTFALL)?;
    let prepared = prepare(&expr);
    assert!(matches!(
        prepared.start(vec![CHECKER], [], 1),
        Err(RunError::RequiresSettlement)
    ));
    let binding = NumericalBinding {
        model: &prepared,
        instances: &[CHECKER],
        columns: &[],
        capacity: 1,
    };
    let plan = compile_settlement(&ir)?;
    let ledger = ir.ledger.as_ref().unwrap();
    let opening = OpeningBalances::bind(&plan, ledger.currency, ledger.openings())?;
    assert!(
        ReplayContext::new(
            REV,
            &opening,
            Some(NumericalBinding {
                instances: &[POLICY],
                ..binding
            })
        )
        .is_err()
    );
    let columns = [(ColumnId(CASH.0), ColumnData::Integer(Box::new([6000])))];
    let forged = NumericalBinding {
        columns: &columns,
        ..binding
    };
    assert!(
        ReplayContext::new(REV, &opening, Some(forged))?
            .start(1, 64)
            .is_err()
    );
    ir.ledger
        .as_mut()
        .unwrap()
        .accounts
        .get_mut(&FUND)
        .unwrap()
        .reader = None;
    let stale = compile_settlement(&ir)?;
    let ledger = ir.ledger.as_ref().unwrap();
    let opening = OpeningBalances::bind(&stale, ledger.currency, ledger.openings())?;
    assert!(matches!(
        ReplayContext::new(REV, &opening, Some(binding)),
        Err(CheckpointError::Incompatible("observation binding"))
    ));
    Ok(())
}

#[test]
fn declared_edits_survive_failure_and_remain_distinct_from_observations() -> Result {
    let mut ir = build(120, 1)?;
    // A second use of the same occurrence sees the committed advance.
    let mut later = ir.schedule.deliveries[&DeliveryId(103)];
    later.available.batch = 2;
    ir.schedule.deliveries.insert(DeliveryId(108), later);
    let plan = compile_settlement(&ir)?;
    let ledger = ir.ledger.as_ref().unwrap();
    let opening = OpeningBalances::bind(&plan, ledger.currency, ledger.openings())?;
    let mut previous = None;
    for origin in [ObservationSource::External, ObservationSource::Intervention] {
        set_source(&mut ir, AMOUNT, origin);
        let expr = compile_output(&ir, SHORTFALL)?;
        let prepared = prepare(&expr);
        let id = ColumnId(AMOUNT.0);
        let columns = [(id, ColumnData::Integer(Box::new([0])))];
        let context = ReplayContext::new(
            REV,
            &opening,
            Some(NumericalBinding {
                model: &prepared,
                instances: &[CHECKER],
                columns: &columns,
                capacity: 1,
            }),
        )?;
        let mut run = context.start(1, 128)?;
        if let Some(ref other) = previous {
            assert!(matches!(
                context.restore(other, 0),
                Err(CheckpointError::Incompatible("numerical plan"))
            ));
        }
        run.edit(id, 0, ScalarValue::Integer(i64::MIN))?;
        for _ in 0..2 {
            run.stage_next(DEADLINE)?.unwrap().commit()?;
        }
        let cut = run.checkpoint();
        assert!(matches!(
            run.stage_next(DEADLINE)?.unwrap().commit(),
            Err(CheckpointError::Activation(ActivationError::Evaluation(_)))
        ));
        assert_eq!(run.checkpoint().as_bytes(), cut.as_bytes());
        assert!(matches!(
            run.simulation()
                .unwrap()
                .population()
                .column(ColumnId(CASH.0)),
            Some(Column::Integer([0]))
        ));
        let mut retry = context.restore(&cut, 64)?;
        let mut attempt = retry.stage_next(DEADLINE)?.unwrap();
        attempt.edit(id, 0, ScalarValue::Integer(12000))?;
        attempt.commit()?;
        assert_eq!(shortfall(&retry), Some(6000));
        let saved = retry.checkpoint();
        let replay = context.restore(&saved, 0)?;
        assert_eq!(shortfall(&replay), Some(6000));
        assert!(retry.first_divergence(&replay)?.is_none());
        let mut next = context.restore(&saved, 64)?;
        next.edit(id, 0, ScalarValue::Integer(i64::MIN))?;
        let before = next.checkpoint();
        assert!(matches!(
            next.stage_next(DEADLINE)?.unwrap().commit(),
            Err(CheckpointError::Activation(ActivationError::Evaluation(_)))
        ));
        assert_eq!(next.checkpoint().as_bytes(), before.as_bytes());
        assert_eq!(shortfall(&next), Some(6000));
        assert!(matches!(
            next.simulation()
                .unwrap()
                .population()
                .column(ColumnId(CASH.0)),
            Some(Column::Integer([6000]))
        ));
        next.edit(id, 0, ScalarValue::Integer(12000))?;
        next.stage_next(DEADLINE)?.unwrap().commit()?;
        assert_eq!(shortfall(&next), Some(2000));
        let restored = context.restore(&next.checkpoint(), 0)?;
        assert!(next.first_divergence(&restored)?.is_none());
        previous = Some(saved);
    }
    Ok(())
}

#[test]
fn scheduled_requirement_failure_preserves_settlement_and_its_revision_invalidates_replay() -> Result
{
    use millrace::{
        AssumptionCategory, AssumptionContentIr, AssumptionId, AssumptionIr, AssumptionRef,
        Comparison, ConstraintIr, ConstraintRole, ConstraintUseIr, EvalError, OperandIr,
        PredicateIr,
    };
    let scenario = |revision, op| -> Result<ModelIr> {
        let mut model = build(120, 1)?;
        let reference = AssumptionRef {
            id: AssumptionId(999),
            revision,
        };
        model.assumptions.insert(AssumptionIr {
            reference,
            category: AssumptionCategory::Scenario,
            name: "coverage".into(),
            statement: "compare cash with observed amount".into(),
            scope: "check".into(),
            origin: file!().into(),
            rationale: "test atomicity".into(),
            content: AssumptionContentIr::Constraint(ConstraintIr {
                guard: None,
                predicate: PredicateIr::Compare {
                    left: OperandIr::Input(CASH),
                    op,
                    right: OperandIr::Input(AMOUNT),
                },
            }),
        })?;
        model.constraints.insert(ConstraintUseIr {
            root: SHORTFALL,
            reference,
            role: ConstraintRole::Required,
        })?;
        Ok(model)
    };
    experiment(&scenario(1, Comparison::AtLeast)?, 1, |context| {
        let mut run = context.start(1, 128)?;
        for _ in 0..2 {
            run.stage_next(DEADLINE)?.unwrap().commit()?;
        }
        let before = run.checkpoint();
        for _ in 0..2 {
            let error = run.stage_next(DEADLINE)?.unwrap().commit().err().unwrap();
            assert!(
                matches!(
                    error,
                    CheckpointError::Activation(ActivationError::Evaluation(
                        EvalError::Requirement {
                            instance: CHECKER,
                            root: SHORTFALL,
                            ..
                        }
                    ))
                ),
                "{error:?}"
            );
            assert_eq!(before.as_bytes(), run.checkpoint().as_bytes());
            assert_eq!(run.settlement().outstanding(DEBT), Some(0));
        }
        experiment(&scenario(2, Comparison::AtLeast)?, 1, |changed| {
            assert!(matches!(
                changed.restore(&before, 0),
                Err(CheckpointError::Incompatible("numerical plan"))
            ));
            Ok(())
        })
    })
}
