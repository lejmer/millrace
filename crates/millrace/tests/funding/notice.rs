use super::facility::{at, build, experiment};
use super::scenario::{BUYER, C7, CHECKER, DEADLINE, NOTICE, POLICY};
use super::{Result, driver};
use millrace::{DeliveryId, Difference, EventPayload, ModelIr};

fn sale(buyer: i64, delay: u64) -> Result<ModelIr> {
    let mut ir = build(60, 1)?;
    let ledger = ir.ledger.as_mut().unwrap();
    ledger.accounts.get_mut(&BUYER).unwrap().opening_minor = buyer;
    let route = &mut ledger.claims.get_mut(&C7).unwrap().notice;
    route.as_mut().unwrap().available = at(DEADLINE + delay, 0);
    Ok(ir)
}

#[test]
fn disclosure_follows_issuance_without_leaking_the_pending_route() -> Result {
    experiment(&sale(8000, 120)?, 1, |a| {
        experiment(&sale(8000, 180)?, 64, |b| {
            let mut left = a.start(1, 128)?;
            let mut right = b.start(2, 128)?;
            for _ in 0..4 {
                assert!(driver::step(&mut left)? && driver::step(&mut right)?);
            }
            assert_eq!(left.first_divergence(&right)?, None);
            drop(left.stage_next(u64::MAX)?.unwrap());
            assert_eq!(left.first_divergence(&right)?, None);
            for run in [&mut left, &mut right] {
                assert!(driver::step(run)?);
                assert!(run.settlement().recipient(POLICY).inbox(NOTICE).is_empty());
                assert_eq!(
                    run.settlement().latest().unwrap().delivered_notices().len(),
                    0
                );
            }
            let change = left.first_divergence(&right)?.unwrap();
            assert_eq!(change.commit, 5);
            let Difference::NoticeIssued(Some(x), Some(y)) = change.difference else {
                panic!("expected changed notice creation");
            };
            for (run, message, delay) in [(&left, x, 120), (&right, y, 180)] {
                assert_eq!(message.id, DeliveryId(104));
                assert_eq!(message.payload, EventPayload::Claim(C7));
                assert_eq!(message.occurred, at(DEADLINE + 60, 0));
                assert_eq!(message.available, at(DEADLINE + delay, 0));
                assert_eq!(
                    run.settlement()
                        .latest()
                        .unwrap()
                        .issued_notices()
                        .collect::<Vec<_>>(),
                    [message]
                );
            }
            assert_eq!(left.first_inbox_divergence(&right, POLICY, NOTICE)?, None);
            let mut restored = b.restore(&right.checkpoint(), 128)?;
            assert_eq!(left.first_divergence(&restored)?, Some(change));
            assert!(driver::step(&mut left)?);
            let first = left
                .first_inbox_divergence(&restored, POLICY, NOTICE)?
                .unwrap();
            assert_eq!((first.left, first.right), (Some(x), None));
            assert!(driver::step(&mut restored)?);
            let observed = left
                .first_inbox_divergence(&restored, POLICY, NOTICE)?
                .unwrap();
            assert_eq!((observed.left, observed.right), (Some(x), Some(y)));
            assert_eq!(
                left.first_inbox_divergence(&restored, CHECKER, NOTICE)?,
                None
            );
            assert_eq!(left.first_inbox_divergence(&left, POLICY, NOTICE)?, None);
            for (run, message) in [(&left, x), (&restored, y)] {
                let batch = run.settlement().latest().unwrap();
                assert_eq!(batch.sequence(), 6);
                assert_eq!(batch.issued_notices().count(), 0);
                assert_eq!(
                    run.settlement().recipient(POLICY).inbox(NOTICE).next(),
                    Some(message)
                );
            }
            Ok(())
        })
    })
}

#[test]
fn a_refused_sale_has_no_issuance_even_if_the_route_moves() -> Result {
    experiment(&sale(0, 120)?, 1, |a| {
        experiment(&sale(0, 180)?, 1, |b| {
            let mut left = a.start(1, 128)?;
            let mut right = b.start(2, 128)?;
            for run in [&mut left, &mut right] {
                while driver::step(run)? {
                    assert_eq!(
                        run.settlement().latest().unwrap().issued_notices().count(),
                        0
                    );
                }
                assert_eq!(run.settlement().sequence(), 5);
                assert_eq!(run.settlement().outstanding(C7), Some(5000));
            }
            assert_eq!(left.first_divergence(&right)?, None);
            assert_eq!(left.first_inbox_divergence(&right, POLICY, NOTICE)?, None);
            Ok(())
        })
    })
}
