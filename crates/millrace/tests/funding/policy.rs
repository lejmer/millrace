use super::facility::{DEBT, DRAW, LENDER, OFFER, RESERVE, START, at, build, experiment};
use super::scenario::{BUYER, C7, FUND, POLICY, sek};
use super::{Result, driver};
use ObservationSource::{DeliveredMoney, PreBalance};
use millrace::{
    AccountId, AccountSlot, AdvanceGuardIr, AdvanceGuardPlan, AdvanceIr, CheckpointError, ClaimId,
    DeliveryId, DeliveryIr, LedgerError, ModelIr, MoneyReadPlan, ObservationSource, OccurrenceId,
    compile_settlement,
};

fn rule(ir: &mut ModelIr) -> &mut AdvanceIr {
    ir.ledger.as_mut().unwrap().advances.get_mut(&DEBT).unwrap()
}

fn principal(ir: &ModelIr) -> Result<i64> {
    experiment(ir, 1, |context| {
        let mut run = context.start(1, 128)?;
        while driver::step(&mut run)? {}
        Ok(run.settlement().outstanding(DEBT).unwrap())
    })
}

#[test]
fn positive_notice_requires_actual_disclosure() -> Result {
    for (delay, buyer, expected) in [
        (239, 8000, 0),
        (240, 8000, 4000),
        (241, 8000, 4000),
        (241, 0, 0),
    ] {
        let mut ir = build(delay, 1)?;
        ir.ledger
            .as_mut()
            .unwrap()
            .accounts
            .get_mut(&BUYER)
            .unwrap()
            .opening_minor = buyer;
        rule(&mut ir).guard = AdvanceGuardIr::Notice {
            claim: C7,
            disclosed: true,
        };
        assert_eq!(principal(&ir)?, expected);
    }
    Ok(())
}

#[test]
fn comparison_reads_the_recipient_balance_before_sale_even_when_both_are_due() -> Result {
    // At 16:01 the buyer pays 5000. The balance falls from 8000 to 3000.
    for (delay, opening, expected) in [(180, 8000, 4000), (181, 8000, 0), (180, 4000, 0)] {
        let mut ir = build(delay, 1)?;
        let buyer = ir
            .ledger
            .as_mut()
            .unwrap()
            .accounts
            .get_mut(&BUYER)
            .unwrap();
        buyer.reader = Some(POLICY);
        buyer.opening_minor = opening;
        rule(&mut ir).guard = AdvanceGuardIr::Greater {
            left: PreBalance(BUYER),
            right: DeliveredMoney,
        };
        assert_eq!(principal(&ir)?, expected);
        rule(&mut ir).guard = AdvanceGuardIr::Greater {
            left: DeliveredMoney,
            right: PreBalance(BUYER),
        };
        assert_eq!(principal(&ir)?, if delay == 181 { 4000 } else { 0 });
    }
    Ok(())
}

#[test]
fn guard_has_no_host_columns_or_implicit_access_to_either_party() -> Result {
    let mut ir = build(60, 1)?;
    for source in [
        PreBalance(RESERVE),
        PreBalance(FUND),
        PreBalance(AccountId(999)),
        ObservationSource::External,
        ObservationSource::Intervention,
    ] {
        rule(&mut ir).guard = AdvanceGuardIr::Greater {
            left: DeliveredMoney,
            right: source,
        };
        assert!(matches!(compile_settlement(&ir),
            Err(LedgerError::InvalidGuardRead { debt: DEBT, source: rejected }) if rejected == source));
    }
    let mut ir = build(60, 1)?;
    let checked = compile_settlement(&ir)?;
    let mut row = checked.advances()[0];
    ir.ledger.as_mut().unwrap().advances.clear();
    for slot in [
        checked.account_slot(FUND).unwrap(),
        AccountSlot::new(999).unwrap(),
    ] {
        row.guard = AdvanceGuardPlan::Greater {
            left: MoneyReadPlan::PreBalance(slot),
            right: MoneyReadPlan::DeliveredMoney,
        };
        assert!(
            compile_settlement(&ir)?
                .with_advances(Box::new([row]))
                .is_none()
        );
    }
    Ok(())
}

#[test]
fn unsupported_delays_fail_even_for_a_suppressed_draw_and_last_successor_executes() -> Result {
    let mut ir = build(241, 1)?;
    for batches in [0, 2, u32::MAX] {
        rule(&mut ir).response_batches = batches;
        assert!(matches!(compile_settlement(&ir),
            Err(LedgerError::UnsupportedResponse { debt: DEBT, batches: b }) if b == batches));
    }
    let mut ir = build(60, 1)?;
    ir.schedule
        .deliveries
        .get_mut(&DeliveryId(106))
        .unwrap()
        .available
        .batch = u32::MAX - 1;
    experiment(&ir, 1, |context| {
        let mut run = context.start(1, 128)?;
        driver::step(&mut run)?;
        driver::step(&mut run)?;
        assert_eq!(
            run.settlement().next_instant(),
            Some(at(START + 60, u32::MAX))
        );
        driver::step(&mut run)?;
        assert_eq!(run.settlement().outstanding(DEBT), Some(4000));
        Ok(())
    })
}

#[test]
fn adjacent_offers_rotate_due_and_new_draws_across_abort_and_restore() -> Result {
    let mut ir = build(60, 1)?;
    let ledger = ir.ledger.as_mut().unwrap();
    ledger.accounts.get_mut(&RESERVE).unwrap().reader = Some(POLICY);
    let mut second = ledger.advances[&DEBT];
    second.offer = DeliveryId(108);
    second.request = OccurrenceId(9);
    second.delivery = DeliveryId(109);
    second.guard = AdvanceGuardIr::Greater {
        left: PreBalance(RESERVE),
        right: DeliveredMoney,
    };
    ledger.advances.insert(ClaimId(9), second);
    let mut occurrence = ir.schedule.occurrences[&OccurrenceId(5)];
    occurrence.payload = sek(7000);
    ir.schedule.occurrences.insert(OccurrenceId(8), occurrence);
    ir.schedule.deliveries.insert(
        second.offer,
        DeliveryIr {
            occurrence: OccurrenceId(8),
            inbox: OFFER,
            available: at(START + 60, 1),
            rank: None,
        },
    );
    experiment(&ir, 1, |context| {
        let mut run = context.start(1, 128)?;
        driver::step(&mut run)?;
        driver::step(&mut run)?;
        let cut = run.checkpoint();
        {
            let attempt = run.stage_next(u64::MAX)?.unwrap();
            assert_eq!(attempt.pending().inbox(LENDER, DRAW).len(), 1);
            assert_eq!(attempt.pending().inbox(POLICY, OFFER).len(), 1);
        }
        assert_eq!(run.checkpoint().as_bytes(), cut.as_bytes());
        driver::step(&mut run)?;
        // 10000 observed before the first approval permits the second
        // request. Only 6000 remains when the lender considers it.
        assert_eq!(run.settlement().outstanding(DEBT), Some(4000));
        let next = run.settlement().pending_draws().next().unwrap();
        assert_eq!(
            (next.id, next.available),
            (second.delivery, at(START + 60, 2))
        );
        let mut restored = context.restore(&run.checkpoint(), 128)?;
        for branch in [&mut run, &mut restored] {
            driver::step(branch)?;
            let batch = branch.settlement().latest().unwrap();
            assert_eq!(batch.inbox(LENDER, DRAW).collect::<Vec<_>>(), [next]);
            assert_eq!(branch.settlement().outstanding(ClaimId(9)), Some(0));
            assert_eq!(branch.settlement().pending_draws().count(), 0);
        }
        assert_eq!(run.first_divergence(&restored)?, None);
        Ok(())
    })
}

#[test]
fn restore_checks_guard_identity_even_before_the_first_offer() -> Result {
    let mut ir = build(60, 1)?;
    ir.ledger
        .as_mut()
        .unwrap()
        .accounts
        .get_mut(&BUYER)
        .unwrap()
        .reader = Some(POLICY);
    let mut previous = None;
    for guard in [
        AdvanceGuardIr::Notice {
            claim: C7,
            disclosed: true,
        },
        AdvanceGuardIr::Notice {
            claim: C7,
            disclosed: false,
        },
        AdvanceGuardIr::Greater {
            left: PreBalance(BUYER),
            right: DeliveredMoney,
        },
        AdvanceGuardIr::Greater {
            left: DeliveredMoney,
            right: PreBalance(BUYER),
        },
    ] {
        rule(&mut ir).guard = guard;
        previous = Some(experiment(&ir, 1, |context| {
            if let Some(cut) = &previous {
                assert!(matches!(
                    context.restore(cut, 128),
                    Err(CheckpointError::Incompatible("settlement plan"))
                ));
            }
            Ok(context.start(1, 128)?.checkpoint())
        })?);
    }
    Ok(())
}
