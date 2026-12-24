#[path = "../examples/replay/driver.rs"]
mod driver;
#[path = "../examples/settlement/scenario.rs"]
mod scenario;

use millrace::{
    BytecodeBackend, Checkpoint, CheckpointError, ClaimId, Column, ColumnData, ColumnId,
    Difference, LogicalInstant, NumericalBinding, OpeningBalances, PreparedModel, RESULT_VERSION,
    ReplayContext, ReplayRevision, ReplayRun, ScalarValue, Selection, Target, compile_output,
    compile_settlement, project_results,
};
use scenario::{AMOUNT, CASH, CHECKER, DEADLINE, FUND, NOTICE, POLICY, SHORTFALL, Timing};

const REV: ReplayRevision = ReplayRevision {
    model: 7,
    data: 9,
    calendar: 23,
};
const ONE: Selection<'static> = Selection::Dense { start: 0, count: 1 };

fn timing(payment: u32, check: u32) -> Timing {
    Timing {
        settlement: LogicalInstant {
            second: DEADLINE,
            batch: payment,
        },
        check_batch: check,
        notice: LogicalInstant {
            second: DEADLINE + 120,
            batch: 0,
        },
    }
}

fn with_context<T>(
    scheduled: bool,
    payment: u32,
    check: u32,
    width: usize,
    work: impl FnOnce(ReplayContext<'_>) -> T,
) -> T {
    let model = scenario::build(timing(payment, check)).unwrap();
    let mut model = model.into_ir();
    if !scheduled {
        model.checks.clear();
    }
    let plan = compile_settlement(&model).unwrap();
    let expression = compile_output(&model, SHORTFALL).unwrap();
    let ledger = model.ledger.as_ref().unwrap();
    let opening = OpeningBalances::bind(&plan, ledger.currency, ledger.openings()).unwrap();
    let prepared = PreparedModel::prepare(
        &expression,
        &BytecodeBackend {
            instruction_limit: 16,
        },
        Target {
            max_lanes: width.try_into().unwrap(),
        },
    )
    .unwrap();
    let columns = [CASH, AMOUNT].map(|id| (ColumnId(id.0), ColumnData::Integer(Box::new([0]))));
    work(
        ReplayContext::new(
            REV,
            &opening,
            Some(NumericalBinding {
                model: &prepared,
                instances: &[CHECKER],
                columns: if scheduled { &[] } else { &columns },
                capacity: 1,
            }),
        )
        .unwrap(),
    )
}

fn gap(run: &ReplayRun<'_>) -> Option<i64> {
    let Some(Column::Integer([gap])) = run.simulation()?.latest()?.column(SHORTFALL) else {
        return None;
    };
    Some(*gap)
}

#[test]
fn recover_every_cut_with_new_plans_workers_and_identical_immediate_views() {
    for (pay, check) in [(0, 1), (0, 0), (1, 0)] {
        let expected = scenario::evaluate(timing(pay, check)).unwrap();
        let cuts = with_context(true, pay, check, 1, |context| {
            let mut run = context.start(1, 141).unwrap();
            let mut cuts = Vec::new();
            loop {
                cuts.push(run.checkpoint().as_bytes().to_vec());
                if !driver::step(&mut run).unwrap() {
                    break;
                }
            }
            cuts
        });
        with_context(true, pay, check, 64, |context| {
            let mut reference = context.start(2, 141).unwrap();
            while driver::step(&mut reference).unwrap() {}
            for (index, bytes) in cuts.iter().enumerate() {
                let snapshot = Checkpoint::from_bytes(bytes).unwrap();
                let mut run = context.restore(&snapshot, 141).unwrap();
                drop(snapshot);
                assert_eq!(run.checkpoint().as_bytes(), bytes);
                assert_eq!(run.settlement().sequence(), index as u64);
                let mut suffix = 0;
                let mut notices = 0;
                while driver::step(&mut run).unwrap() {
                    suffix += 1;
                    let batch = run.settlement().latest().unwrap();
                    assert!(batch.inbox(CHECKER, NOTICE).is_empty());
                    for item in batch.inbox(POLICY, NOTICE) {
                        assert_eq!(item.available, expected.notice_at);
                        assert_eq!(item.occurred, timing(pay, check).settlement);
                        notices += 1;
                    }
                    assert_eq!(run.checkpoint().as_bytes(), cuts[index + suffix]);
                }
                assert_eq!(suffix + index + 1, cuts.len());
                assert_eq!(notices, usize::from(index + 1 < cuts.len()));
                assert_eq!(gap(&run), Some(expected.shortfall_ore));
                assert_eq!(run.settlement().outstanding(ClaimId(7)), Some(0));
                assert_eq!(run.first_divergence(&reference).unwrap(), None);
                let mut trace = run.trace().unwrap();
                let mut paid = 0;
                while let Some(commit) = trace.next_commit().unwrap() {
                    let batch = commit.settlement.unwrap();
                    paid += batch.outcomes().len();
                    assert_eq!(
                        batch
                            .external_deliveries()
                            .iter()
                            .any(|d| d.recipient == CHECKER),
                        commit.numerical.is_some()
                    );
                }
                assert_eq!(paid, 1);
            }
        });
    }
}

#[test]
fn overflow_abandonment_and_full_journal_never_publish_half_a_batch() {
    with_context(false, 0, 0, 1, |context| {
        let mut run = context.start(11, 256).unwrap();
        let mut attempted = run.stage_next(DEADLINE).unwrap().unwrap();
        attempted
            .edit(ColumnId(CASH.0), 0, ScalarValue::Integer(6000))
            .unwrap();
        attempted
            .edit(ColumnId(AMOUNT.0), 0, ScalarValue::Integer(i64::MIN))
            .unwrap();
        assert!(matches!(
            attempted.commit_checked(ONE),
            Err(CheckpointError::Activation(_))
        ));
        let prior = run.checkpoint();
        assert_eq!(prior.manifest().settlements, 0);
        let mut restored = context.restore(&prior, 0).unwrap();
        assert!(matches!(
            restored
                .simulation()
                .unwrap()
                .population()
                .column(ColumnId(AMOUNT.0)),
            Some(Column::Integer([i64::MIN]))
        ));
        assert!(matches!(
            restored
                .stage_next(DEADLINE)
                .unwrap()
                .unwrap()
                .commit_checked(ONE),
            Err(CheckpointError::Capacity)
        ));
        assert_eq!(restored.checkpoint().as_bytes(), prior.as_bytes());
        let mut retry = context.restore(&prior, 256).unwrap();
        let _ = std::mem::ManuallyDrop::new(retry.stage_next(DEADLINE).unwrap().unwrap());
        for selection in [ONE, Selection::Sparse(&[1])] {
            assert!(matches!(
                retry
                    .stage_next(DEADLINE)
                    .unwrap()
                    .unwrap()
                    .commit_checked(selection),
                Err(CheckpointError::Activation(_))
            ));
            assert_eq!(retry.checkpoint().as_bytes(), prior.as_bytes());
            assert_eq!(retry.settlement().balance(CHECKER, FUND), Some(6000));
        }
        assert!(host_step(&mut retry).unwrap());
        assert_eq!(gap(&retry), Some(4000));
        assert_eq!(retry.settlement().pending(), 1);
    });
}

#[test]
fn siblings_retain_frozen_explanations_and_report_first_changed_input() {
    with_context(false, 0, 0, 1, |context| {
        let mut parent = context.start(7, 512).unwrap();
        host_step(&mut parent).unwrap();
        let before = parent.checkpoint();
        let explain = |r: &ReplayRun<'_>| {
            project_results(r.simulation().unwrap(), RESULT_VERSION)
                .unwrap()
                .explain(0)
                .unwrap()
        };
        let frozen = explain(&parent);
        assert!(context.branch(&before, 7, 0).is_err());
        let mut a = context.branch(&before, 8, 200).unwrap();
        let mut b = context.branch(&before, 9, 200).unwrap();
        a.edit(ColumnId(CASH.0), 0, ScalarValue::Integer(11000))
            .unwrap();
        assert_eq!(explain(&a), frozen);
        assert!(a.activate(Selection::Sparse(&[2])).is_err());
        b.activate(ONE).unwrap();
        assert_eq!(gap(&b), Some(4000));
        assert_eq!(explain(&parent), frozen);
        drop(parent);
        a.activate(ONE).unwrap();
        assert_eq!(gap(&a), Some(0));
        let changed = a.first_divergence(&b).unwrap().unwrap();
        assert_eq!(changed.commit, 2);
        assert!(matches!(
            changed.difference,
            Difference::Input {
                column: ColumnId(1),
                ..
            }
        ));
        let fork = a.checkpoint();
        assert_eq!(fork.manifest().parent.unwrap().0, 7);
        drop(a);
        drop(before);
        let mut continued = context
            .restore(&Checkpoint::from_bytes(fork.as_bytes()).unwrap(), 0)
            .unwrap();
        assert_eq!(gap(&continued), Some(0));
        assert!(host_step(&mut continued).unwrap());
        assert_eq!(b.settlement().pending(), 1);
        assert_eq!(gap(&b), Some(4000));
    });
}

#[test]
fn reject_torn_files_stale_plans_and_wrong_revisions_without_replacing_a_good_file() {
    let snapshot = with_context(true, 0, 0, 1, |context| {
        let mut run = context.start(1, 256).unwrap();
        driver::step(&mut run).unwrap();
        run.checkpoint()
    });
    let bytes = snapshot.as_bytes();
    for len in 0..bytes.len() {
        assert!(Checkpoint::from_bytes(&bytes[..len]).is_err());
    }
    for i in 0..bytes.len() {
        let mut corrupt = bytes.to_vec();
        corrupt[i] ^= 1;
        assert!(Checkpoint::from_bytes(&corrupt).is_err());
    }
    with_context(true, 1, 0, 1, |context| {
        assert!(matches!(
            context.restore(&snapshot, 0),
            Err(CheckpointError::Incompatible("settlement plan"))
        ));
    });
    let dir = std::env::temp_dir().join(format!(
        "millrace-checkpoint-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("run");
    let partial = dir.join("run.partial");
    snapshot.save(&path).unwrap();
    std::fs::write(&partial, b"interrupted").unwrap();
    assert!(snapshot.save(&path).is_err());
    assert_eq!(std::fs::read(&partial).unwrap(), b"interrupted");
    assert!(matches!(
        Checkpoint::load(&path, bytes.len() - 1),
        Err(CheckpointError::Capacity)
    ));
    assert_eq!(
        Checkpoint::load(&path, bytes.len()).unwrap().as_bytes(),
        bytes
    );
    std::fs::remove_file(partial).unwrap();
    snapshot.save(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

// Deliberately host-driven fixture for testing external input corrections.
fn host_step(run: &mut ReplayRun<'_>) -> Result<bool, CheckpointError> {
    let Some(mut pending) = run.stage_next(u64::MAX)? else {
        return Ok(false);
    };
    if let Some(mail) = pending.pending().inbox(CHECKER, scenario::DUE).next() {
        let cash = pending.pending().balance(CHECKER, FUND).unwrap();
        let millrace::EventPayload::Money { minor_units, .. } = mail.payload else {
            unreachable!()
        };
        pending.edit(ColumnId(CASH.0), 0, ScalarValue::Integer(cash))?;
        pending.edit(ColumnId(AMOUNT.0), 0, ScalarValue::Integer(minor_units))?;
        pending.commit_checked(ONE)?;
    } else {
        pending.commit()?;
    }
    Ok(true)
}

#[test]
fn live_cut_keeps_frozen_and_edited_values_and_counts_mixed_commits() {
    with_context(false, 1, 0, 1, |context| {
        let cash = |r: &mut ReplayRun<'_>, n| {
            r.edit(ColumnId(CASH.0), 0, ScalarValue::Integer(n))
                .unwrap()
        };
        let mut parent = context.start(1, 512).unwrap();
        parent.activate(ONE).unwrap();
        assert!(host_step(&mut parent).unwrap()); // joint
        assert!(host_step(&mut parent).unwrap()); // calendar only
        cash(&mut parent, 7000);
        let point = parent.branch_point();
        assert!(matches!(
            point.branch(1, 0),
            Err(CheckpointError::Incompatible("child identity"))
        ));
        assert!(matches!(
            point.branch(2, usize::MAX),
            Err(CheckpointError::Capacity)
        ));
        let mut a = point.branch(2, 256).unwrap();
        let mut b = context.branch(point.checkpoint(), 2, 256).unwrap();
        for r in [&mut a, &mut b] {
            assert_eq!(gap(r), Some(4000));
            assert!(r.activate(Selection::Sparse(&[1])).is_err());
            r.activate(ONE).unwrap();
            assert_eq!(gap(r), Some(3000));
        }
        assert_eq!(a.checkpoint().as_bytes(), b.checkpoint().as_bytes());
        cash(&mut a, 8000);
        assert_eq!(point.first_divergence(&a, &b).unwrap(), None);
        a.activate(ONE).unwrap();
        let check = |a: &ReplayRun<'_>, b: &ReplayRun<'_>| {
            let full = a.first_divergence(b).unwrap();
            assert_eq!(point.first_divergence(a, b).unwrap(), full);
            let d = full.unwrap();
            assert_eq!(d.commit, 5);
            d.difference
        };
        assert_eq!(check(&a, &b), Difference::End { left_ended: false });
        b.activate(ONE).unwrap();
        cash(&mut a, 7000);
        for r in [&mut a, &mut b] {
            r.activate(ONE).unwrap();
            assert!(host_step(r).unwrap());
        }
        assert_eq!(gap(&a), gap(&b));
        assert!(matches!(check(&a, &b), Difference::Input { .. }));
        assert_eq!(gap(&parent), Some(4000));
        assert_eq!(
            point.checkpoint().as_bytes(),
            parent.checkpoint().as_bytes()
        );

        let restored = context.restore(&a.checkpoint(), 0).unwrap();
        let nested = restored.branch_point();
        let mut x = nested.branch(3, 32).unwrap();
        let y = nested.branch(4, 0).unwrap();
        x.activate(ONE).unwrap();
        let d = nested.first_divergence(&x, &y).unwrap();
        assert_eq!(d, x.first_divergence(&y).unwrap());
        assert_eq!(d.unwrap().commit, 8);
    });
}

#[test]
fn equal_ids_lengths_and_final_values_do_not_identify_a_shared_history() {
    with_context(false, 0, 0, 1, |context| {
        let make = |n| {
            let mut r = context.start(1, 128).unwrap();
            for value in [n, 10] {
                r.edit(ColumnId(AMOUNT.0), 0, ScalarValue::Integer(value))
                    .unwrap();
                r.activate(ONE).unwrap();
            }
            r
        };
        let parent = make(8);
        let point = parent.branch_point();
        let a = point.branch(2, 0).unwrap();
        let b = make(9).branch_point().branch(2, 0).unwrap();
        assert_eq!(gap(&a), gap(&b));
        let diff = point.first_divergence(&a, &b).unwrap();
        assert_eq!(diff, a.first_divergence(&b).unwrap());
        assert_eq!(diff.unwrap().commit, 1);
    });
}

#[test]
fn changed_opening_with_unchanged_revisions_requires_full_payment_evidence() {
    let mut model = scenario::build(timing(0, 1)).unwrap().into_ir();
    model.checks.clear();
    let plan = compile_settlement(&model).unwrap();
    let ledger = model.ledger.as_ref().unwrap();
    let opening = OpeningBalances::bind(&plan, ledger.currency, ledger.openings()).unwrap();
    let changed = OpeningBalances::bind(
        &plan,
        ledger.currency,
        ledger
            .openings()
            .map(|(id, n)| (id, if id == scenario::BUYER { 0 } else { n })),
    )
    .unwrap();
    let mut a = ReplayContext::new(REV, &opening, None)
        .unwrap()
        .start(1, 0)
        .unwrap();
    let other = ReplayContext::new(REV, &changed, None).unwrap();
    let mut b = other.start(1, 0).unwrap();
    for run in [&mut a, &mut b] {
        while driver::step(run).unwrap() {}
    }
    let cut = a.branch_point();
    assert!(matches!(
        other.branch(cut.checkpoint(), 2, 0),
        Err(CheckpointError::Incompatible(_))
    ));
    let left = cut.branch(2, 0).unwrap();
    let right = b.branch_point().branch(3, 0).unwrap();
    let diff = cut.first_divergence(&left, &right).unwrap();
    assert_eq!(diff, left.first_divergence(&right).unwrap());
    let Difference::Payment(Some(l), Some(r)) = diff.unwrap().difference else {
        panic!("expected payment")
    };
    assert_eq!((l.opening_cash, r.opening_cash), (8000, 0));
}
