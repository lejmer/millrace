//! Isolate repeated operations at a frozen deadline. Compare with full
//! storage and funding sweeps before attributing an end-to-end change.
#[path = "../examples/funding/facility.rs"]
pub mod facility;
#[path = "../examples/settlement/scenario.rs"]
pub mod scenario;

use facility::{DEBT, DRAW, LENDER, at, build};
use millrace::{DeliveryId, OpeningBalances, SettlementRun, compile_settlement};
use millrace_accounting::Ledger;
use scenario::{CHECKER, DEADLINE, DUE, FUND, LEDGER, NOTICE, POLICY};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};
use std::alloc::System;
use std::hint::black_box;
use std::time::Instant;

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn measure(label: &str, mut work: impl FnMut()) {
    const REPEATS: usize = 200_000;

    let mut samples = [0.; 7];

    for pass in 0..=samples.len() {
        let region = Region::new(ALLOCATOR);
        let start = Instant::now();

        for _ in 0..REPEATS {
            work();
        }

        let ns = start.elapsed().as_secs_f64() * 1e9 / REPEATS as f64;

        assert_eq!(region.change(), Stats::default());

        if pass != 0 {
            samples[pass - 1] = ns;
        }
    }

    samples.sort_by(f64::total_cmp);
    println!("{label}_ns={samples:.2?}");
}

fn main() {
    // All three plans have the same external calendar. Only the exercise
    // rule changes. The second offer use arrives after the measured cut.
    let mut ir = build(120, 1).unwrap();
    let mut later = ir.schedule.deliveries[&DeliveryId(106)];

    later.available = at(DEADLINE + 1, 0);
    ir.schedule.deliveries.insert(DeliveryId(108), later);

    let rule = ir.ledger.as_mut().unwrap().advances.remove(&DEBT).unwrap();

    for offer in [None, Some(DeliveryId(108)), Some(rule.offer)] {
        if let Some(id) = offer {
            let mut active = rule;

            active.offer = id;
            ir.ledger.as_mut().unwrap().advances.insert(DEBT, active);
        }

        let due = offer == Some(rule.offer);
        let plan = compile_settlement(&ir).unwrap();
        let data = ir.ledger.as_ref().unwrap();
        let opening = OpeningBalances::bind(&plan, data.currency, data.openings()).unwrap();
        let mut run = SettlementRun::new(&opening);

        for _ in 0..2 {
            run.stage_next(DEADLINE).unwrap().unwrap().commit();
        }

        let instant = at(DEADLINE, 1);

        assert_eq!(run.next_instant(), Some(instant));
        assert_eq!(run.pending_draws().count(), usize::from(due));
        println!("offer={offer:?} due={due}");

        measure("select", || {
            black_box(black_box(&run).next_instant());
        });

        let mut ledger = Ledger::new(&opening);

        measure("reset", || {
            black_box(&mut ledger).reset_staging();
        });

        measure("abort", || {
            let attempt = black_box(&mut run).stage_next(DEADLINE).unwrap().unwrap();
            let _ = black_box(attempt);
        });

        assert_eq!(run.sequence(), 2);
        assert_eq!(run.balance(LEDGER, FUND), Some(6000));

        let attempt = run.stage_next(DEADLINE).unwrap().unwrap();

        assert_eq!(attempt.instant(), instant);

        for (label, reader, port, expected) in [
            ("external", CHECKER, DUE, 1),
            ("empty", POLICY, NOTICE, 0),
            ("draw", LENDER, DRAW, usize::from(due)),
        ] {
            assert_eq!(attempt.inbox(reader, port).len(), expected);

            measure(label, || {
                for delivery in black_box(&attempt).inbox(reader, port) {
                    black_box(delivery);
                }
            });
        }

        let batch = attempt.commit();

        assert_eq!(batch.draws().count(), usize::from(due));

        assert_eq!(
            run.balance(LEDGER, FUND),
            Some(if due {
                10000
            } else {
                6000
            })
        );

        assert_eq!(
            run.outstanding(DEBT),
            offer.map(|_| if due {
                4000
            } else {
                0
            })
        );
    }
}
