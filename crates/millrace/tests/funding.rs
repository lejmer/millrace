#[path = "../examples/replay/driver.rs"]
mod driver;
#[path = "../examples/funding/facility.rs"]
mod facility;
#[path = "funding/notice.rs"]
mod notice;
#[path = "funding/policy.rs"]
mod policy;
#[path = "../examples/settlement/scenario.rs"]
pub mod scenario;

use facility::{
    DEBT, DRAW, LENDER, OFFER, RESERVE, START, TRIGGER, at, build, experiment, shortfall,
};
use millrace::{
    Checkpoint, CheckpointError, ClaimId, Column, ColumnId, DeliveryId, Difference, LedgerError,
    ModelIr, OccurrenceId, PostingError, Selection, compile_settlement,
};
use millrace_accounting::Ledger;
use scenario::{BUYER, C7, CASH, CHECKER, DEADLINE, FUND, LEDGER, NOTICE, POLICY};
use std::error::Error;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn reverse_declarations(model: &mut ModelIr) {
    let events = std::mem::take(&mut model.schedule.deliveries);
    model.schedule.deliveries.extend(events.into_iter().rev());
    let occurrences = std::mem::take(&mut model.schedule.occurrences);
    model
        .schedule
        .occurrences
        .extend(occurrences.into_iter().rev());
}

#[test]
fn recover_every_cut_with_new_plan_and_prepared_worker() -> Result {
    for (delay, priority, expected) in [(60, 1, 0), (120, 1, 4000), (120, 2, 0)] {
        let cuts = experiment(&build(delay, priority)?, 1, |context| {
            let mut run = context.start(1, 128)?;
            let mut cuts = vec![run.checkpoint()];
            let mut seen = (0, 0, 0);
            while driver::step(&mut run)? {
                let ledger = run.settlement();
                let batch = ledger.latest().unwrap();
                let now = batch.instant();
                assert_eq!(
                    batch.inbox(LENDER, DRAW).len(),
                    usize::from(now == at(START + delay, 1))
                );
                let loan = ledger.loan(DEBT).unwrap();
                assert_eq!((loan.lender, loan.borrower), (RESERVE, FUND));
                let cash = |id| ledger.balance(LEDGER, id).unwrap();
                assert_eq!(cash(BUYER) + cash(FUND) + cash(RESERVE), 24000);
                assert_eq!(
                    cash(FUND) + ledger.outstanding(C7).unwrap() - loan.principal_minor,
                    11000
                );
                assert_eq!(ledger.recipient(POLICY).balance(FUND), None);
                assert!(batch.inbox(POLICY, DRAW).is_empty());
                assert_eq!(
                    batch.inbox(POLICY, NOTICE).len(),
                    usize::from(now == at(DEADLINE + 120, 0))
                );
                if now == at(START, 0) {
                    assert_eq!(batch.inbox(LENDER, TRIGGER).len(), 1);
                    assert!(batch.inbox(POLICY, OFFER).is_empty());
                    assert!(ledger.pending_draws().next().is_none());
                }
                if now == at(START + delay, 0) {
                    assert_eq!(
                        batch.inbox(POLICY, OFFER).next().unwrap().occurred,
                        at(START, 0)
                    );
                    assert_eq!(loan.principal_minor, 0);
                    let request = ledger.pending_draws().next().unwrap();
                    assert_eq!(
                        (request.id, request.occurrence),
                        (DeliveryId(107), OccurrenceId(6))
                    );
                    assert_eq!((request.source, request.recipient), (POLICY, LENDER));
                    assert_eq!(request.occurred, now);
                    assert_eq!(request.available, at(now.second, 1));
                    assert_eq!(ledger.next_instant(), Some(request.available));
                    assert_eq!(batch.issued_draws().collect::<Vec<_>>(), [request]);
                    assert!(batch.inbox(LENDER, DRAW).is_empty());
                }
                if now == at(START + delay, 1) {
                    assert_eq!(
                        batch.inbox(LENDER, DRAW).next().unwrap().id,
                        DeliveryId(107)
                    );
                    assert_eq!(batch.draws().next().unwrap().1, loan);
                    assert_eq!(batch.accounts_touched(), 2);
                    assert_eq!(loan.principal_minor, 4000);
                    assert_eq!(cash(FUND), 10000);
                    assert_eq!(cash(RESERVE), 6000);
                }
                if now == at(DEADLINE, priority) {
                    assert_eq!(shortfall(&run), Some(expected));
                    let check = run.simulation().unwrap().latest().unwrap();
                    assert!(
                        matches!(check.input(ColumnId(CASH.0)),Some(Column::Integer([x])) if *x == 10000-expected)
                    );
                }
                seen.0 += batch.draws().count();
                seen.1 += batch.outcomes().len();
                seen.2 += batch.delivered_notices().count();
                cuts.push(run.checkpoint());
            }
            assert_eq!(seen, (1, 1, 1));
            assert_eq!(run.settlement().pending(), 0);
            assert_eq!(run.settlement().balance(LEDGER, BUYER), Some(3000));
            assert_eq!(run.settlement().balance(LEDGER, FUND), Some(15000));
            assert_eq!(run.settlement().outstanding(C7), Some(0));
            assert_eq!(shortfall(&run), Some(expected));
            Ok(cuts)
        })?;
        let mut ir = build(delay, priority)?;
        reverse_declarations(&mut ir);
        experiment(&ir, 64, |context| {
            let mut reference = context.start(1, 128)?;
            while driver::step(&mut reference)? {}
            for (i, saved) in cuts.iter().enumerate() {
                let bytes = Checkpoint::from_bytes(saved.as_bytes())?;
                let mut run = context.restore(&bytes, 128)?;
                assert_eq!(run.checkpoint().as_bytes(), saved.as_bytes());
                if i == 2 {
                    assert_eq!(run.settlement().pending_draws().count(), 1);
                    assert_eq!(run.settlement().outstanding(DEBT), Some(0));
                }
                for cut in &cuts[i + 1..] {
                    assert!(driver::step(&mut run)?);
                    assert_eq!(run.checkpoint().as_bytes(), cut.as_bytes());
                }
                assert!(!driver::step(&mut run)?);
                assert_eq!(reference.first_divergence(&run)?, None);
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn only_delivery_to_policy_can_suppress_the_request() -> Result {
    // At 16:01 C7 pays. The fund learns this at 16:02, even if a check
    // has already seen the posted money.
    for (delay, buyer, expected) in [
        (181, 8000, 4000),
        (240, 8000, 0),
        (241, 8000, 0),
        (241, 0, 4000),
    ] {
        let mut ir = build(delay, 1)?;
        ir.ledger
            .as_mut()
            .unwrap()
            .accounts
            .get_mut(&BUYER)
            .unwrap()
            .opening_minor = buyer;
        experiment(&ir, 8, |context| {
            let mut run = context.start(1, 128)?;
            let mut requests = 0;
            while driver::step(&mut run)? {
                requests += run.settlement().latest().unwrap().issued_draws().count();
            }
            assert_eq!(requests, usize::from(expected != 0));
            assert_eq!(run.settlement().outstanding(DEBT), Some(expected));
            assert_eq!(run.settlement().pending(), 0);
            assert_eq!(
                run.settlement().sequence(),
                4 + u64::from(buyer > 0 && delay != 240) + u64::from(expected != 0)
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn abandoned_attempt_and_joint_failure_leave_one_request() -> Result {
    experiment(&build(120, 1)?, 1, |context| {
        let mut run = context.start(1, 128)?;
        assert!(driver::step(&mut run)?);
        assert!(run.stage_next(DEADLINE - 1)?.is_none());
        let before = run.checkpoint();
        {
            let offer = run.stage_next(DEADLINE)?.unwrap();
            assert_eq!(offer.pending().inbox(POLICY, OFFER).len(), 1);
        }
        assert_eq!(run.checkpoint().as_bytes(), before.as_bytes());
        assert!(driver::step(&mut run)?);
        let pending = run.checkpoint();
        for _ in 0..2 {
            let attempt = run.stage_next(DEADLINE)?.unwrap();
            assert_eq!(attempt.pending().inbox(LENDER, DRAW).len(), 1);
            assert_eq!(attempt.pending().balance(CHECKER, FUND), Some(6000));
            assert!(matches!(
                attempt.commit_checked(Selection::Sparse(&[1])),
                Err(CheckpointError::Activation(_))
            ));
            assert_eq!(run.checkpoint().as_bytes(), pending.as_bytes());
        }
        let mut child = context.branch(&pending, 2, 128)?;
        assert!(driver::step(&mut child)?);
        assert_eq!(child.settlement().outstanding(DEBT), Some(4000));
        assert_eq!(run.settlement().outstanding(DEBT), Some(0));
        assert!(driver::step(&mut run)?);
        assert_eq!(child.first_divergence(&run)?, None);
        assert_eq!(shortfall(&run), Some(4000));
        Ok(())
    })
}

#[test]
fn principal_and_cash_require_the_same_checked_postings() -> Result {
    let model = build(60, 1)?;
    let plan = compile_settlement(&model)?;
    let ledger = model.ledger.as_ref().unwrap();
    let opening = millrace::OpeningBalances::bind(&plan, ledger.currency, ledger.openings())?;
    let slot = plan.advance_slot(DEBT).unwrap();
    let due = plan.advances()[slot.index()]
        .request_delivery(&plan)
        .available;
    let mut run = Ledger::new(&opening);
    let sibling = Ledger::new(&opening);
    let state = |book: &Ledger<'_>| {
        (
            book.balance(LEDGER, RESERVE).unwrap(),
            book.balance(LEDGER, FUND).unwrap(),
            book.outstanding(DEBT).unwrap(),
        )
    };
    let original = (10000, 6000, 0);

    {
        let abandoned = run.stage_with_draws(due, &[slot])?;
        assert_eq!(state(abandoned.ledger()), original);
    }
    assert_eq!(state(run.stage_idle(due).commit()), original);

    // The second draw fails after the first slot has already been approved.
    assert!(matches!(
        run.stage_with_draws(due, &[slot, slot]),
        Err(PostingError::InvalidDraw)
    ));
    assert_eq!(state(run.stage(due)?.commit()), original);

    let funded = (6000, 10000, 4000);
    assert_eq!(state(run.stage_with_draws(due, &[slot])?.commit()), funded);
    assert!(matches!(
        run.stage_with_draws(due, &[slot]),
        Err(PostingError::InvalidDraw)
    ));
    assert_eq!(state(&run), funded);
    assert_eq!(state(&sibling), original);
    Ok(())
}

#[test]
fn failed_credit_cannot_leave_debt_or_consume_the_draw() -> Result {
    let mut ir = build(60, 1)?;
    ir.ledger
        .as_mut()
        .unwrap()
        .accounts
        .get_mut(&FUND)
        .unwrap()
        .opening_minor = i64::MAX;
    // Exercise the accounting boundary directly as well as the scheduler.
    let plan = compile_settlement(&ir)?;
    let ledger = ir.ledger.as_ref().unwrap();
    let opening = millrace::OpeningBalances::bind(&plan, ledger.currency, ledger.openings())?;
    let slot = plan.advance_slot(DEBT).unwrap();
    let due = plan.advances()[slot.index()]
        .request_delivery(&plan)
        .available;
    let mut book = Ledger::new(&opening);
    assert!(matches!(
        book.stage_with_draws(due, &[slot]),
        Err(PostingError::BalanceOverflow(FUND))
    ));
    let committed = book.stage_with_draws(due, &[])?.commit();
    assert_eq!(committed.balances(), opening.balances());
    assert_eq!(committed.loan(DEBT).unwrap().principal_minor, 0);

    experiment(&ir, 1, |context| {
        let mut run = context.start(1, 128)?;
        driver::step(&mut run)?;
        driver::step(&mut run)?;
        let cut = run.checkpoint();
        for _ in 0..2 {
            assert!(matches!(
                run.stage_next(DEADLINE),
                Err(CheckpointError::Settlement(PostingError::BalanceOverflow(
                    FUND
                )))
            ));
            assert_eq!(run.settlement().pending_draws().count(), 1);
            assert_eq!(run.settlement().outstanding(DEBT), Some(0));
            assert_eq!(run.settlement().balance(LEDGER, RESERVE), Some(10000));
            assert_eq!(run.checkpoint().as_bytes(), cut.as_bytes());
        }
        Ok(())
    })
}

#[test]
fn refusal_consumes_the_offer_and_trace_names_the_first_changed_draw() -> Result {
    let mut ir = build(60, 1)?;
    ir.ledger
        .as_mut()
        .unwrap()
        .accounts
        .get_mut(&RESERVE)
        .unwrap()
        .opening_minor = 3999;
    experiment(&ir, 1, |context| {
        let mut refused = context.start(1, 128)?;
        while driver::step(&mut refused)? {}
        assert_eq!(shortfall(&refused), Some(4000));
        assert_eq!(refused.settlement().outstanding(DEBT), Some(0));
        assert_eq!(refused.settlement().pending(), 0);
        experiment(&build(60, 1)?, 1, |other| {
            let mut accepted = other.start(1, 128)?;
            while driver::step(&mut accepted)? {}
            let change = refused.first_divergence(&accepted)?.unwrap();
            assert_eq!(change.commit, 3);
            assert!(
                matches!(change.difference,Difference::Loan(Some((_,l)),Some((_,r))) if l.principal_minor==0 && r.principal_minor==4000)
            );
            Ok(())
        })
    })
}

#[test]
fn priority_change_affects_the_deadline_commit_and_invalidates_resume() -> Result {
    experiment(&build(120, 1)?, 1, |context| {
        let mut early = context.start(1, 128)?;
        while driver::step(&mut early)? {}
        experiment(&build(120, 2)?, 1, |other| {
            assert!(matches!(
                other.restore(&early.checkpoint(), 128),
                Err(CheckpointError::Incompatible(_))
            ));
            let mut late = other.start(1, 128)?;
            while driver::step(&mut late)? {}
            let change = early.first_divergence(&late)?.unwrap();
            assert_eq!(change.commit, 3);
            assert_eq!((shortfall(&early), shortfall(&late)), (Some(4000), Some(0)));
            Ok(())
        })
    })
}

#[test]
fn reject_forged_or_unobservable_requests_before_execution() -> Result {
    let mut ir = build(60, 1)?;
    let rule = ir.ledger.as_ref().unwrap().advances[&DEBT];
    ir.ledger.as_mut().unwrap().advances.insert(
        ClaimId(9),
        millrace::AdvanceIr {
            request: OccurrenceId(9),
            delivery: DeliveryId(109),
            ..rule
        },
    );
    assert!(matches!(
        compile_settlement(&ir),
        Err(LedgerError::InvalidOffer(_))
    ));
    ir.ledger.as_mut().unwrap().advances.remove(&ClaimId(9));
    ir.schedule.inboxes.get_mut(&DRAW).unwrap().sources.clear();
    assert!(matches!(
        compile_settlement(&ir),
        Err(LedgerError::InvalidDrawInbox(DEBT))
    ));
    let mut ir = build(60, 1)?;
    ir.schedule.inboxes.get_mut(&NOTICE).unwrap().recipient = CHECKER;
    assert!(matches!(
        compile_settlement(&ir),
        Err(LedgerError::InvalidNoticeGuard(DEBT))
    ));
    let mut ir = build(60, 1)?;
    ir.ledger
        .as_mut()
        .unwrap()
        .advances
        .get_mut(&DEBT)
        .unwrap()
        .delivery = DeliveryId(104);
    assert!(matches!(
        compile_settlement(&ir),
        Err(LedgerError::DuplicateDelivery(DeliveryId(104)))
    ));
    let mut ir = build(60, 1)?;
    ir.schedule
        .deliveries
        .get_mut(&DeliveryId(106))
        .unwrap()
        .available
        .batch = u32::MAX;
    assert!(matches!(
        compile_settlement(&ir),
        Err(LedgerError::InvalidOffer(DEBT))
    ));
    Ok(())
}

#[test]
fn simultaneous_offers_and_sale_share_one_checked_write_set() -> Result {
    let mut ir = build(120, 1)?;
    let ledger = ir.ledger.as_mut().unwrap();
    let mut other = ledger.advances[&DEBT];
    // Both approvals and the sale share the check batch. Reverse the order
    // of debt IDs and request IDs to exercise the two distinct indexes.
    other.delivery = DeliveryId(100);
    other.request = OccurrenceId(7);
    other.offer = DeliveryId(108);
    ir.schedule
        .occurrences
        .insert(OccurrenceId(8), ir.schedule.occurrences[&OccurrenceId(5)]);
    let offer = ir.schedule.deliveries[&DeliveryId(106)];
    ir.schedule.deliveries.insert(
        other.offer,
        millrace::DeliveryIr {
            occurrence: OccurrenceId(8),
            ..offer
        },
    );
    ir.schedule
        .deliveries
        .get_mut(&DeliveryId(102))
        .unwrap()
        .available = at(DEADLINE, 1);
    ir.schedule
        .occurrences
        .get_mut(&OccurrenceId(2))
        .unwrap()
        .at = at(DEADLINE, 1);
    ledger.advances.insert(ClaimId(9), other);
    assert!(matches!(
        compile_settlement(&ir),
        Err(LedgerError::CompetingAdvance { .. })
    ));
    other.lender = BUYER;
    ir.ledger
        .as_mut()
        .unwrap()
        .advances
        .insert(ClaimId(9), other);
    assert!(matches!(
        compile_settlement(&ir),
        Err(LedgerError::CompetingAdvance { .. })
    ));
    other.lender = millrace::AccountId(4);
    let ledger = ir.ledger.as_mut().unwrap();
    ledger
        .accounts
        .insert(other.lender, ledger.accounts[&RESERVE]);
    ledger.advances.insert(ClaimId(9), other);
    experiment(&ir, 4, |context| {
        let mut run = context.start(1, 128)?;
        driver::step(&mut run)?;
        driver::step(&mut run)?;
        let cut = run.checkpoint();
        assert_eq!(run.settlement().pending_draws().count(), 2);
        let mut resumed = context.restore(&cut, 128)?;
        driver::step(&mut resumed)?;
        let batch = resumed.settlement().latest().unwrap();
        assert_eq!(batch.accounts_touched(), 4);
        assert_eq!(
            batch
                .inbox(LENDER, DRAW)
                .map(|d| d.id.0)
                .collect::<Vec<_>>(),
            [100, 107]
        );
        assert_eq!(
            batch.draws().map(|(_, p)| p.debt.0).collect::<Vec<_>>(),
            [9, 8]
        );
        assert_eq!(resumed.settlement().balance(LEDGER, FUND), Some(19000));
        assert_eq!(resumed.settlement().outstanding(C7), Some(0));
        assert_eq!(
            resumed.settlement().loan(ClaimId(9)).unwrap().lender,
            other.lender
        );
        assert_eq!(resumed.settlement().loan(DEBT).unwrap().lender, RESERVE);
        assert_eq!(shortfall(&resumed), Some(4000));
        Ok(())
    })
}

#[test]
fn changes_to_the_request_rule_invalidate_the_checkpoint_even_with_identical_calendar() -> Result {
    let mut ir = build(60, 1)?;
    let cut = experiment(&ir, 1, |context| {
        let mut run = context.start(1, 128)?;
        driver::step(&mut run)?;
        driver::step(&mut run)?;
        Ok(run.checkpoint())
    })?;
    ir.ledger
        .as_mut()
        .unwrap()
        .advances
        .get_mut(&DEBT)
        .unwrap()
        .request = OccurrenceId(8);
    experiment(&ir, 1, |context| {
        assert!(matches!(
            context.restore(&cut, 128),
            Err(CheckpointError::Incompatible("settlement plan"))
        ));
        Ok(())
    })
}

#[test]
fn independent_deadline_blocks_cannot_change_same_batch_cash() -> Result {
    use millrace::{
        BytecodeBackend, ColumnData, InstanceId, OpeningBalances, PreparedModel, SettlementRun,
        Target, compile_output,
    };
    use scenario::{AMOUNT, SHORTFALL};

    let mut ir = build(120, 1)?;
    // This test uses an independent host kernel over six contracts.
    ir.checks.clear();
    let plan = compile_settlement(&ir)?;
    let ledger = ir.ledger.as_ref().unwrap();
    let opening = OpeningBalances::bind(&plan, ledger.currency, ledger.openings())?;
    let expression = compile_output(&ir, SHORTFALL)?;
    let prepared = PreparedModel::prepare(
        &expression,
        &BytecodeBackend {
            instruction_limit: 16,
        },
        Target {
            max_lanes: 2.try_into()?,
        },
    )
    .unwrap();
    // Six independent contract amounts evaluated by the same authorised
    // checker. Move whole two-row VM blocks and compare by stable ID.
    let amounts = [5000, 6000, 6001, 8000, 10000, 15000];
    for order in [[0, 1, 2, 3, 4, 5], [4, 5, 0, 1, 2, 3], [2, 3, 4, 5, 0, 1]] {
        let mut run = SettlementRun::new(&opening);
        run.stage_next(START)?.unwrap().commit();
        run.stage_next(DEADLINE)?.unwrap().commit();
        let pending = run.stage_next(DEADLINE)?.unwrap();
        let cash = pending.balance(CHECKER, FUND).unwrap();
        let mut checker = prepared
            .start(
                (0..6).map(InstanceId).collect(),
                [
                    (ColumnId(CASH.0), ColumnData::Integer(Box::new([cash; 6]))),
                    (ColumnId(AMOUNT.0), ColumnData::Integer(Box::new(amounts))),
                ],
                6,
            )
            .unwrap();
        let (batch, result) = pending
            .stage_check(&mut checker, Selection::Sparse(&order))
            .unwrap()
            .commit();
        let Some(Column::Integer(gaps)) = result.column(SHORTFALL) else {
            panic!("missing shortfalls")
        };
        for (instance, &gap) in result.instances().iter().zip(gaps) {
            assert_eq!(gap, (amounts[instance.0 as usize] - 6000).max(0));
        }
        assert_eq!(batch.draws().count(), 1);
        assert_eq!(run.balance(LEDGER, FUND), Some(10000));
        assert_eq!(run.outstanding(DEBT), Some(4000));
    }
    Ok(())
}

#[test]
fn live_branches_match_recovery_at_every_funding_boundary() -> Result {
    for delay in [60, 120] {
        experiment(&build(delay, 1)?, 1, |context| {
            let mut parent = context.start(1, 128)?;
            loop {
                // Leave unpublished postings or a proposed draw in scratch.
                let before = parent.checkpoint();
                let more = parent.stage_next(u64::MAX)?.is_some();
                let point = parent.branch_point();
                let mut live = point.branch(2, 128)?;
                let mut replayed = context.branch(point.checkpoint(), 2, 128)?;
                loop {
                    assert_eq!(
                        live.checkpoint().as_bytes(),
                        replayed.checkpoint().as_bytes()
                    );
                    let ledger = live.settlement();
                    let expected = replayed.settlement();
                    assert_eq!(ledger.loan(DEBT), expected.loan(DEBT));
                    assert!(ledger.pending_draws().eq(expected.pending_draws()));
                    assert_eq!(ledger.next_instant(), expected.next_instant());
                    assert_eq!(shortfall(&live), shortfall(&replayed));
                    if let Some(batch) = expected.latest() {
                        let actual = ledger.latest().unwrap();
                        assert!(actual.issued_draws().eq(batch.issued_draws()));
                        assert!(actual.draws().eq(batch.draws()));
                        assert!(actual.delivered_notices().eq(batch.delivered_notices()));
                        assert!(actual.outcomes().eq(batch.outcomes()));
                    }
                    assert_eq!(point.first_divergence(&live, &replayed)?, None);
                    if !driver::step(&mut live)? {
                        assert!(!driver::step(&mut replayed)?);
                        break;
                    }
                    assert_eq!(
                        point.first_divergence(&live, &replayed)?,
                        live.first_divergence(&replayed)?
                    );
                    assert!(driver::step(&mut replayed)?);
                }
                assert_eq!(parent.checkpoint().as_bytes(), before.as_bytes());
                assert_eq!(driver::step(&mut parent)?, more);
                if !more {
                    break;
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}
