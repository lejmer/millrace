//! Sparse postings. Vary only the number of unrelated balance rows.
use std::alloc::System;
use std::hint::black_box;
use std::time::Instant;

use millrace::{
    AccountId, AccountIr, ClaimId, ClaimIr, Currency, DeliveryId, DeliveryIr, EventPayload,
    EventType, InboxId, InboxIr, InboxPolicy, InstanceId, LedgerIr, LogicalInstant, ModelBuilder,
    OccurrenceId, OccurrenceIr, OpeningBalances, SettlementRun, SettlementStatus,
    lower_to_settlement_plan, validate_settlement,
};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const SOURCE: InstanceId = InstanceId(8);
const OWNER: InstanceId = InstanceId(9);
const INBOX: InboxId = InboxId(1);
const PAYMENTS: u64 = 1024;
const BUYER: AccountId = AccountId(0);
const FUND: AccountId = AccountId(u64::MAX);

fn build(count: u64) -> ModelBuilder {
    let mut model = ModelBuilder::new();
    model
        .declare_inbox(
            INBOX,
            InboxIr {
                recipient: OWNER,
                sources: [SOURCE].into(),
                payload: EventType::Claim,
                policy: InboxPolicy::Collect,
            },
        )
        .unwrap();
    let mut ledger = LedgerIr::new(Currency::SEK, INBOX);
    for id in (0..count - 1).map(AccountId).chain([FUND]) {
        let opening_minor = if id == BUYER { PAYMENTS as i64 } else { 0 };
        ledger.accounts.insert(
            id,
            AccountIr {
                opening_minor,
                reader: None,
            },
        );
    }
    for i in 0..PAYMENTS {
        let at = LogicalInstant {
            second: i,
            batch: 0,
        };
        let occurrence = OccurrenceId(i);
        ledger.claims.insert(
            ClaimId(i),
            ClaimIr {
                payer: BUYER,
                payee: FUND,
                amount_minor: 1,
                priority: None,
                notice: None,
            },
        );
        model
            .declare_occurrence(
                occurrence,
                OccurrenceIr {
                    source: SOURCE,
                    at,
                    payload: EventPayload::Claim(ClaimId(i)),
                },
            )
            .unwrap();
        model
            .declare_delivery(
                DeliveryId(i),
                DeliveryIr {
                    occurrence,
                    inbox: INBOX,
                    available: at,
                    rank: None,
                },
            )
            .unwrap();
    }
    model.declare_ledger(ledger).unwrap();
    model
}

fn sweep(opening: &OpeningBalances<'_>, abort_first: bool) -> (f64, f64, Stats) {
    let init = Region::new(ALLOCATOR);
    let start = Instant::now();
    let mut run = SettlementRun::new(black_box(opening));
    let init_us = start.elapsed().as_secs_f64() * 1e6;
    let traffic = init.change();
    let region = Region::new(ALLOCATOR);
    let start = Instant::now();
    for i in 0..PAYMENTS {
        if abort_first {
            let discarded = run.stage_next(i).unwrap().unwrap();
            black_box(discarded.inbox(OWNER, INBOX));
        }
        let batch = run.stage_next(i).unwrap().unwrap().commit();
        assert_eq!(batch.accounts_touched(), 2);
        let mut outcomes = batch.outcomes();
        assert_eq!(outcomes.len(), 1);
        let outcome = outcomes.next().unwrap();
        assert_eq!(
            (outcome.claim, outcome.status),
            (ClaimId(i), SettlementStatus::Paid)
        );
        black_box(batch);
    }
    let per_payment = start.elapsed().as_secs_f64() * 1e9 / PAYMENTS as f64;
    assert_eq!(region.change(), Stats::default());
    assert_eq!((run.sequence(), run.pending()), (PAYMENTS, 0));
    assert_eq!(run.balance(OWNER, BUYER), Some(0));
    assert_eq!(run.balance(OWNER, FUND), Some(PAYMENTS as i64));
    for i in 0..PAYMENTS {
        assert_eq!(run.outstanding(ClaimId(i)), Some(0));
    }
    (init_us, per_payment, traffic)
}

// Deterministic, strided stable IDs. Include absent IDs in the same proportion
// at each population size. No selection construction in the timed loop.
fn lookup(run: &SettlementRun<'_>, count: u64) {
    const PROBES: u64 = 100_000;
    let mut samples = [0.; 7];
    let region = Region::new(ALLOCATOR);
    for pass in 0..=samples.len() {
        let start = Instant::now();
        for i in 0..PROBES {
            let id = if i.is_multiple_of(10) {
                count
            } else {
                i * 7919 % (count - 1)
            };
            let balance = run.balance(OWNER, AccountId(black_box(id)));
            assert_eq!(balance.is_some(), id < count);
            black_box(balance);
        }
        let elapsed = start.elapsed();
        if pass > 0 {
            samples[pass - 1] = elapsed.as_secs_f64() * 1e9 / PROBES as f64;
        }
    }
    assert_eq!(region.change(), Stats::default());
    samples.sort_by(f64::total_cmp);
    println!("lookup ns/id {samples:.2?}");
}

fn main() {
    for count in [1_000, 10_000, 100_000, 1_000_000] {
        let model = build(count);
        let compile = Region::new(ALLOCATOR);
        let start = Instant::now();
        let checked = validate_settlement(model.as_ir()).unwrap();
        let validation = start.elapsed();
        let start = Instant::now();
        let plan = lower_to_settlement_plan(&checked);
        drop(checked);
        let elapsed = start.elapsed();
        let traffic = compile.change();
        println!(
            "N {count} validation {validation:?} lowering {elapsed:?} plan {} B {traffic:?}",
            plan.allocated_bytes()
        );
        let ledger = model.as_ir().ledger.as_ref().unwrap();
        let start = Instant::now();
        let opening = OpeningBalances::bind(&plan, ledger.currency, ledger.openings()).unwrap();
        println!(
            "binding {:?} opening {} B",
            start.elapsed(),
            opening.allocated_bytes()
        );
        lookup(&SettlementRun::new(&opening), count);
        for retry in [false, true] {
            let (_, _, init) = sweep(&opening, retry);
            let mut setup = [0.; 7];
            let mut samples = [0.; 7];
            for i in 0..samples.len() {
                let (us, ns, traffic) = sweep(&opening, retry);
                assert_eq!(traffic, init);
                setup[i] = us;
                samples[i] = ns;
            }
            setup.sort_by(f64::total_cmp);
            samples.sort_by(f64::total_cmp);
            println!("retry={retry} setup us {setup:.2?} ns/payment {samples:.2?} init {init:?}");
        }
    }
}
