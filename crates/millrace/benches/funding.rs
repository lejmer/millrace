//! Scheduled draws, joint publication, abort, capture and recovery.
#[path = "../examples/replay/driver.rs"]
mod driver;
#[path = "../examples/funding/facility.rs"]
pub mod facility;
#[path = "../examples/settlement/scenario.rs"]
pub mod scenario;
use facility::{DEBT, DRAW, LENDER, OFFER, RESERVE, START, at, build, shortfall};
use millrace::{
    AccountId, AdvanceGuardIr, AdvanceIr, BytecodeBackend, ClaimId, DeliveryId, DeliveryIr,
    ModelIr, NumericalBinding, ObservationSource, OccurrenceId, OpeningBalances, PreparedModel,
    ReplayContext, ReplayRevision, ReplayRun, Target, compile_output, lower_to_settlement_plan,
    validate_settlement,
};
use scenario::{BUYER, CHECKER, DEADLINE, FUND, LEDGER, NOTICE, POLICY, SHORTFALL};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};
use std::alloc::System;
use std::hint::black_box;
use std::time::Instant;

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn fixture(n: u64, wide: bool) -> ModelIr {
    let mut ir = build(120, 1).unwrap();
    let ledger = ir.ledger.as_mut().unwrap();
    // Keep the entire request stream identical. The sale follows all offers.
    if std::env::args().any(|arg| arg == "--balance") {
        ledger.accounts.get_mut(&BUYER).unwrap().reader = Some(POLICY);
        ledger.advances.get_mut(&DEBT).unwrap().guard = AdvanceGuardIr::Greater {
            left: ObservationSource::PreBalance(BUYER),
            right: ObservationSource::DeliveredMoney,
        };
    }
    let rule = ledger.advances[&DEBT];
    for i in 1..n {
        let lender = AccountId(100 + i);
        let mut reserve = ledger.accounts[&RESERVE];
        if i % 2 == 1 {
            reserve.opening_minor = 3999;
        }
        ledger.accounts.insert(lender, reserve);
        let occurrence = OccurrenceId(1000 + i * 2);
        let offer = DeliveryId(1000 + i * 2);
        let available = at(DEADLINE, if wide { 0 } else { 2 * i as u32 });
        ir.schedule
            .occurrences
            .insert(occurrence, ir.schedule.occurrences[&OccurrenceId(5)]);
        ir.schedule.deliveries.insert(
            offer,
            DeliveryIr {
                occurrence,
                inbox: OFFER,
                available,
                rank: None,
            },
        );
        ledger.advances.insert(
            ClaimId(100 + i),
            AdvanceIr {
                offer,
                lender,
                request: OccurrenceId(occurrence.0 + 1),
                delivery: DeliveryId(offer.0 + 1),
                ..rule
            },
        );
    }
    ir
}

fn measure<T>(op: impl FnOnce() -> T) -> (T, f64, Stats) {
    let region = Region::new(ALLOCATOR);
    let clock = Instant::now();
    let value = black_box(op());
    let us = clock.elapsed().as_secs_f64() * 1e6;
    (value, us, region.change())
}

fn drain(run: &mut ReplayRun<'_>, n: u64, retry: bool) {
    let mut counts = (0, 0, 0, 0);
    while run.settlement().pending() != 0 {
        if retry {
            let attempt = run.stage_next(u64::MAX).unwrap().unwrap();
            black_box(attempt.pending().inbox(LENDER, DRAW).count());
        }
        assert!(driver::step(run).unwrap());
        let batch = run.settlement().latest().unwrap();
        for (request, position) in batch.draws() {
            assert_eq!(request.recipient, LENDER);
            counts.0 += 1;
            counts.1 += u64::from(position.principal_minor == 4000);
            black_box((request, position));
        }
        counts.2 += batch.outcomes().len();
        counts.3 += batch.inbox(POLICY, NOTICE).len();
    }
    assert_eq!(counts, (n, n.div_ceil(2), 1, 1));
    assert_eq!(shortfall(run), Some(4000));
    assert_eq!(
        run.settlement().balance(LEDGER, FUND),
        Some(11000 + n.div_ceil(2) as i64 * 4000)
    );
}

fn probe(n: u64, wide: bool) {
    let ir = fixture(n, wide);
    println!(
        "guard={:?}",
        ir.ledger.as_ref().unwrap().advances[&DEBT].guard
    );
    let (checked, validate, validation) = measure(|| validate_settlement(&ir).unwrap());
    let (plan, lower, lowering) = measure(|| lower_to_settlement_plan(&checked));
    drop(checked);
    let ledger = ir.ledger.as_ref().unwrap();
    let (opening, bind, _) =
        measure(|| OpeningBalances::bind(&plan, ledger.currency, ledger.openings()).unwrap());
    let expression = compile_output(&ir, SHORTFALL).unwrap();
    drop(ir);
    let prepared = PreparedModel::prepare(
        &expression,
        &BytecodeBackend {
            instruction_limit: 16,
        },
        Target {
            max_lanes: 1.try_into().unwrap(),
        },
    )
    .unwrap();
    let (context, stamp, _) = measure(|| {
        ReplayContext::new(
            ReplayRevision {
                model: 24,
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
        )
        .unwrap()
    });
    println!(
        "n={n} wide={wide} plan={} validation_us={validate:.2} lowering_us={lower:.2} binding_us={bind:.2} stamp_us={stamp:.2} validate={validation:?} lower={lowering:?}",
        plan.allocated_bytes()
    );
    let mut samples = [[0.; 7]; 7];
    for pass in 0..=7 {
        let total = Region::new(ALLOCATOR);
        let (mut run, init, alloc) = measure(|| context.start(1, 128).unwrap());
        let (_, prefix, traffic) = measure(|| {
            assert!(driver::step(&mut run).unwrap());
            assert_eq!(run.settlement().latest().unwrap().instant(), at(START, 0));
            assert!(driver::step(&mut run).unwrap());
        });
        assert_eq!(traffic, Stats::default());
        let pending = if wide { n as usize } else { 1 };
        assert_eq!(run.settlement().pending_draws().count(), pending);
        let (snapshot, save, capture) = measure(|| run.checkpoint());
        assert_eq!(snapshot.as_bytes().len(), 144);
        let (mut replica, load, restore) = measure(|| context.restore(&snapshot, 128).unwrap());
        assert_eq!(replica.settlement().pending_draws().count(), pending);
        let (_, hot, a) = measure(|| drain(&mut run, n, false));
        let (_, retry, b) = measure(|| drain(&mut replica, n, true));
        assert_eq!((a, b), (Stats::default(), Stats::default()));
        assert_eq!(run.checkpoint().as_bytes(), replica.checkpoint().as_bytes());
        assert_eq!(run.first_divergence(&replica).unwrap(), None);
        let (_, drop_us, _) = measure(|| drop((run, snapshot, replica)));
        let usage = total.change();
        assert_eq!(usage.bytes_allocated, usage.bytes_deallocated);
        if pass == 0 {
            println!("init={alloc:?} capture={capture:?} restore={restore:?}");
        } else {
            for (row, v) in samples
                .iter_mut()
                .zip([init, prefix, save, load, hot, retry, drop_us])
            {
                row[pass - 1] = v;
            }
        }
    }
    for (name, mut row) in [
        "init", "prefix", "capture", "restore", "suffix", "retry", "drop",
    ]
    .into_iter()
    .zip(samples)
    {
        row.sort_by(f64::total_cmp);
        println!("{name}_us={row:.2?}");
    }
}

fn main() {
    probe(1, false);
    for n in [1000, 100_000] {
        probe(n, false);
        probe(n, true);
    }
}
