//! Per-plan and per-run storage, queue pressure and batch width.
//! Use a separate process so the global allocator sees only this workload.
use std::alloc::System;
use std::hint::black_box;
use std::time::Instant;

use millrace::{
    AccountId, AccountIr, AccountPlan, ClaimId, ClaimIr, ClaimPlan, Currency, DeliveryId,
    DeliveryIr, DeliveryPlan, EventPayload, EventType, InboxId, InboxIr, InboxPolicy, InstanceId,
    LedgerIr, LogicalInstant, ModelBuilder, NoticeIr, NoticePlan, OccurrenceId, OccurrenceIr,
    OpeningBalances, PostingError, RequestPlan, SettlementRun, SettlementStatus,
    lower_to_settlement_plan, validate_settlement,
};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const OWNER: InstanceId = InstanceId(1);
const SCHEDULER: InstanceId = InstanceId(2);
const POLICY: InstanceId = InstanceId(3);
const REQUEST: InboxId = InboxId(1);
const NOTICE: InboxId = InboxId(2);
const BUYER: AccountId = AccountId(0);
const FUND: AccountId = AccountId(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Case {
    Dormant,
    Unissued,
    Plain,
    Sparse,
    Serial,
    Shuffled,
    Backlog,
    Burst,
    Permuted,
    Gaps,
    Refused,
    Wide,
    Scatter,
    Mixed,
    Thin,
    Rejected,
    Gather,
}

fn at(second: u64) -> LogicalInstant {
    LogicalInstant { second, batch: 0 }
}

impl Case {
    fn requests(self, n: u64) -> u64 {
        match self {
            Self::Dormant | Self::Unissued => 0,
            Self::Gaps => 2,
            _ => n,
        }
    }

    fn wide(self) -> bool {
        matches!(
            self,
            Self::Wide | Self::Scatter | Self::Mixed | Self::Thin | Self::Rejected | Self::Gather
        )
    }

    fn scattered(self) -> bool {
        matches!(
            self,
            Self::Scatter | Self::Mixed | Self::Thin | Self::Rejected
        )
    }

    fn affordable(self, i: u64) -> bool {
        match self {
            Self::Mixed => i.is_multiple_of(2),
            Self::Thin => i.is_multiple_of(100),
            Self::Rejected | Self::Refused => false,
            _ => true,
        }
    }

    fn request_at(self, i: u64) -> LogicalInstant {
        match self {
            _ if self.wide() => at(0),
            _ => at(2 * i),
        }
    }

    fn notice_at(self, i: u64, n: u64) -> Option<LogicalInstant> {
        match self {
            Self::Dormant | Self::Plain => None,
            _ if self.wide() => None,
            Self::Sparse if !i.is_multiple_of(100) => None,
            Self::Backlog => Some(at(2 * n + i)),
            Self::Burst | Self::Permuted | Self::Gaps => Some(at(2 * n)),
            _ => Some(at(2 * i + 1)),
        }
    }

    fn notice_id(self, i: u64, n: u64) -> u64 {
        if matches!(self, Case::Shuffled | Case::Permuted) {
            return n + (i * 7919) % n;
        }
        n + i
    }

    fn opening(self, n: u64) -> i64 {
        if matches!(self, Self::Refused | Self::Gather | Self::Rejected) {
            return 0;
        }
        n as i64
    }

    fn build(self, n: u64) -> ModelBuilder {
        let mut model = ModelBuilder::new();
        for (inbox, recipient, source) in [(REQUEST, OWNER, SCHEDULER), (NOTICE, POLICY, OWNER)] {
            model
                .declare_inbox(
                    inbox,
                    InboxIr {
                        recipient,
                        sources: [source].into(),
                        payload: EventType::Claim,
                        policy: InboxPolicy::Collect,
                    },
                )
                .unwrap();
        }
        let mut ledger = LedgerIr::new(Currency::SEK, REQUEST);
        ledger.accounts.insert(
            BUYER,
            AccountIr {
                opening_minor: self.opening(n),
                reader: None,
            },
        );
        let payees = if self.scattered() || self == Self::Gather {
            n
        } else {
            1
        };
        for id in 1..=payees {
            ledger.accounts.insert(
                AccountId(id),
                AccountIr {
                    opening_minor: i64::from(self == Self::Gather),
                    reader: None,
                },
            );
        }
        for i in 0..n {
            let notice = self.notice_at(i, n).map(|available| NoticeIr {
                occurrence: OccurrenceId(self.notice_id(i, n)),
                delivery: DeliveryId(self.notice_id(i, n)),
                inbox: NOTICE,
                available,
            });
            // A stride coprime to all probed sizes visits every payee once.
            let (payer, payee) = if self == Self::Gather {
                (AccountId(i + 1), BUYER)
            } else {
                (BUYER, AccountId(1 + i * 7919 % payees))
            };
            ledger.claims.insert(
                ClaimId(i),
                ClaimIr {
                    payer,
                    payee,
                    amount_minor: if matches!(self, Self::Mixed | Self::Thin) && !self.affordable(i)
                    {
                        n as i64 + 1
                    } else {
                        1
                    },
                    priority: Some(i.try_into().unwrap()),
                    notice,
                },
            );
            if self.requests(n) != 0 && (self != Self::Gaps || i == 0 || i + 1 == n) {
                let instant = self.request_at(i);
                let occurrence = OccurrenceId(i);
                model
                    .declare_occurrence(
                        occurrence,
                        OccurrenceIr {
                            source: SCHEDULER,
                            at: instant,
                            payload: EventPayload::Claim(ClaimId(i)),
                        },
                    )
                    .unwrap();
                model
                    .declare_delivery(
                        DeliveryId(i),
                        DeliveryIr {
                            occurrence,
                            inbox: REQUEST,
                            available: instant,
                            rank: None,
                        },
                    )
                    .unwrap();
            }
        }
        model.declare_ledger(ledger).unwrap();
        model
    }

    // Expected peak outstanding notices, largest delivery batch, total deliveries.
    fn pressure(self, n: u64) -> (u64, u64, u64) {
        match self {
            Self::Sparse => (1, 1, n.div_ceil(100)),
            Self::Serial | Self::Shuffled => (1, 1, n),
            Self::Backlog => (n, 1, n),
            Self::Burst | Self::Permuted => (n, n, n),
            Self::Gaps => (2, 2, 2),
            _ => (0, 0, 0),
        }
    }
}

fn benchmark(case: Case, n: u64) {
    let model = case.build(n);
    let region = Region::new(ALLOCATOR);
    let start = Instant::now();
    let checked = validate_settlement(model.as_ir()).unwrap();
    let validation = start.elapsed();
    let start = Instant::now();
    let plan = lower_to_settlement_plan(&checked);
    drop(checked);
    let lowering = start.elapsed();
    let traffic = region.change();
    assert_eq!(
        traffic.bytes_allocated - traffic.bytes_deallocated,
        plan.allocated_bytes()
    );
    println!(
        "{case:?} n={n} plan={} validation={validation:?} lowering={lowering:?} compile={traffic:?}",
        plan.allocated_bytes()
    );
    let ledger = model.as_ir().ledger.as_ref().unwrap();
    let binding = Region::new(ALLOCATOR);
    let start = Instant::now();
    let opening = OpeningBalances::bind(&plan, ledger.currency, ledger.openings()).unwrap();
    let elapsed = start.elapsed();
    let traffic = binding.change();
    assert_eq!(
        traffic.bytes_allocated - traffic.bytes_deallocated,
        opening.allocated_bytes()
    );
    println!(
        "opening={} binding={elapsed:?} bind={traffic:?}",
        opening.allocated_bytes()
    );
    drop(model);
    verify(case, n, &opening);
    if case == Case::Gather {
        verify_overflow(&plan, n);
    }
    measure::<1>(&opening, case, n);
    if n == 100_000
        && matches!(
            case,
            Case::Plain | Case::Serial | Case::Backlog | Case::Wide | Case::Scatter | Case::Thin
        )
    {
        measure::<8>(&opening, case, n);
    }
}

// One overflowing account must veto the entire batch.
// Reuse the same plan and retry the failed instant without rebuilding a run.
fn verify_overflow(plan: &millrace::SettlementPlan, n: u64) {
    let balances = std::iter::once((BUYER, i64::MAX)).chain((1..=n).map(|id| (AccountId(id), 1)));
    let opening = OpeningBalances::bind(plan, Currency::SEK, balances).unwrap();
    let mut run = SettlementRun::new(&opening);
    let mut times = [0.; 7];
    let region = Region::new(ALLOCATOR);
    for pass in 0..=times.len() {
        let start = Instant::now();
        assert!(matches!(
            run.stage_next(0),
            Err(PostingError::BalanceOverflow(BUYER))
        ));
        if pass != 0 {
            times[pass - 1] = start.elapsed().as_secs_f64() * 1e6;
        }
        assert_eq!(
            (run.pending(), run.sequence(), run.next_instant()),
            (n as usize, 0, Some(at(0)))
        );
        assert!(run.latest().is_none());
    }
    assert_eq!(region.change(), Stats::default());
    assert_eq!(run.balance(OWNER, BUYER), Some(i64::MAX));
    for i in 0..n {
        assert_eq!(run.outstanding(ClaimId(i)), Some(1));
        assert_eq!(run.balance(OWNER, AccountId(i + 1)), Some(1));
    }
    times.sort_by(f64::total_cmp);
    println!("overflow n={n} failed_us={times:.2?} allocations=0");
}

// Audit each event outside the timed sweeps. Dropping every first attempt
// exercises both queue and posting rollback, including a full burst.
fn verify(case: Case, n: u64, opening: &OpeningBalances<'_>) {
    let mut run = SettlementRun::new(opening);
    let requests = case.requests(n);
    let paid = match case {
        Case::Refused | Case::Rejected => 0,
        Case::Mixed => n.div_ceil(2),
        Case::Thin => n.div_ceil(100),
        _ => requests,
    };
    let (mut processed, mut delivered, mut peak, mut width) = (0, 0, 0, 0);
    let region = Region::new(ALLOCATOR);
    while let Some(instant) = run.next_instant() {
        let before = (run.pending(), run.sequence());
        {
            let attempt = run.stage_next(u64::MAX).unwrap().unwrap();
            assert_eq!(attempt.instant(), instant);
            black_box(attempt.inbox(POLICY, NOTICE));
        }
        assert_eq!((run.pending(), run.sequence()), before);
        let batch = run.stage_next(u64::MAX).unwrap().unwrap().commit();
        assert_eq!(batch.instant(), instant);
        assert_eq!(batch.sequence(), before.1 + 1);
        for outcome in batch.outcomes() {
            let id = if case == Case::Gaps && processed == 1 {
                n - 1
            } else {
                processed
            };
            assert_eq!(outcome.claim, ClaimId(id));
            assert_eq!(outcome.delivery, DeliveryId(id));
            assert_eq!(outcome.occurrence, OccurrenceId(id));
            assert_eq!(instant, case.request_at(id));
            let expected = if !case.affordable(id) {
                SettlementStatus::InsufficientFunds
            } else {
                SettlementStatus::Paid
            };
            assert_eq!(outcome.status, expected);
            processed += 1;
        }
        if case.wide() {
            let touched = match case {
                Case::Wide => 2,
                Case::Rejected => 0,
                _ => paid as usize + 1,
            };
            assert_eq!(batch.accounts_touched(), touched);
        }
        let notices = batch.inbox(POLICY, NOTICE);
        width = width.max(notices.len() as u64);
        for d in notices {
            let id = if case == Case::Permuted {
                assert_eq!(d.id, DeliveryId(n + delivered));
                let EventPayload::Claim(ClaimId(i)) = d.payload else {
                    panic!("expected claim");
                };
                assert!(i < n);
                i
            } else if case == Case::Sparse {
                100 * delivered
            } else if case == Case::Gaps && delivered == 1 {
                n - 1
            } else {
                delivered
            };
            assert_eq!(d.id, DeliveryId(case.notice_id(id, n)));
            assert_eq!(d.occurrence, OccurrenceId(case.notice_id(id, n)));
            assert_eq!(d.payload, EventPayload::Claim(ClaimId(id)));
            assert_eq!(d.occurred, case.request_at(id));
            assert_eq!(Some(d.available), case.notice_at(id, n));
            assert_eq!(d.available, instant);
            delivered += 1;
        }
        let pending = run.pending() as u64 - (requests - processed);
        peak = peak.max(pending);
    }
    assert_eq!(region.change(), Stats::default());
    assert_eq!((peak, width, delivered), case.pressure(n));
    assert_eq!((processed, run.pending()), (requests, 0));
    if case == Case::Gather {
        assert_eq!(run.balance(OWNER, BUYER), Some(n as i64));
        for id in 1..=n {
            assert_eq!(run.balance(OWNER, AccountId(id)), Some(0));
        }
    } else {
        assert_eq!(
            run.balance(OWNER, BUYER),
            Some(case.opening(n) - paid as i64)
        );
        if case.scattered() {
            for i in 0..n {
                assert_eq!(
                    run.balance(OWNER, AccountId(1 + i * 7919 % n)),
                    Some(i64::from(case.affordable(i)))
                );
            }
        } else {
            assert_eq!(run.balance(OWNER, FUND), Some(paid as i64));
        }
    }
    for i in 0..n {
        let outstanding = match case {
            Case::Gaps if i > 0 && i + 1 < n => 1,
            Case::Dormant | Case::Unissued | Case::Refused | Case::Rejected => 1,
            Case::Mixed | Case::Thin if !case.affordable(i) => n as i64 + 1,
            _ => 0,
        };
        assert_eq!(run.outstanding(ClaimId(i)), Some(outstanding));
    }
    println!("pending_peak={peak} due_max={width} delivered={delivered} retry_allocations=0");
}

fn sweep<const RUNS: usize, const RETRY: bool>(
    opening: &OpeningBalances<'_>,
    case: Case,
    n: u64,
) -> (Stats, f64, f64, f64) {
    let setup = Region::new(ALLOCATOR);
    let start = Instant::now();
    let mut runs: [_; RUNS] = std::array::from_fn(|_| SettlementRun::new(black_box(opening)));
    let init_us = start.elapsed().as_secs_f64() * 1e6;
    let traffic = setup.change();
    let hot = Region::new(ALLOCATOR);
    let start = Instant::now();
    let mut requests = 0;
    let mut notices = 0;
    while runs[0].pending() != 0 {
        for run in &mut runs {
            if RETRY {
                let attempt = run.stage_next(u64::MAX).unwrap().unwrap();
                for notice in attempt.inbox(POLICY, NOTICE) {
                    black_box(notice);
                }
            }
            let batch = run.stage_next(u64::MAX).unwrap().unwrap().commit();
            for outcome in batch.outcomes() {
                black_box(outcome);
                requests += 1;
            }
            for notice in batch.inbox(POLICY, NOTICE) {
                black_box(notice);
                notices += 1;
            }
            black_box(batch);
        }
    }
    let elapsed = start.elapsed();
    assert_eq!(hot.change(), Stats::default());
    assert_eq!(requests, case.requests(n) as usize * RUNS);
    assert_eq!(notices, case.pressure(n).2 as usize * RUNS);
    assert!(runs.iter().all(|run| run.pending() == 0));
    let start = Instant::now();
    drop(runs);
    let teardown_us = start.elapsed().as_secs_f64() * 1e6;
    let total = setup.change();
    assert_eq!(total.bytes_allocated, total.bytes_deallocated);
    (traffic, init_us, elapsed.as_secs_f64() * 1e6, teardown_us)
}

fn measure<const RUNS: usize>(opening: &OpeningBalances<'_>, case: Case, n: u64) {
    let (traffic, _, _, _) = sweep::<RUNS, false>(opening, case, n);
    let mut retry = [0.; 7];
    if case.requests(n) != 0 {
        sweep::<RUNS, true>(opening, case, n);
        for sample in &mut retry {
            let (current, _, elapsed, _) = sweep::<RUNS, true>(opening, case, n);
            assert_eq!(traffic, current);
            *sample = elapsed;
        }
        retry.sort_by(f64::total_cmp);
    }
    let mut setup = [0.; 7];
    let mut drain = [0.; 7];
    let mut teardown = [0.; 7];
    for i in 0..7 {
        let (current, us, elapsed, drop_us) = sweep::<RUNS, false>(opening, case, n);
        assert_eq!(traffic, current);
        setup[i] = us;
        drain[i] = elapsed;
        teardown[i] = drop_us;
    }
    setup.sort_by(f64::total_cmp);
    drain.sort_by(f64::total_cmp);
    teardown.sort_by(f64::total_cmp);
    let live = traffic.bytes_allocated - traffic.bytes_deallocated;
    println!(
        "{case:?} n={n} runs={RUNS} live={live} setup_us={setup:.2?} drain_us={drain:.2?} retry_us={retry:.2?} teardown_us={teardown:.2?} init={traffic:?}"
    );
}

#[path = "storage/checkpoints.rs"]
mod checkpoints;

fn main() {
    if std::env::args().any(|arg| arg == "comparisons") {
        checkpoints::comparisons();
        return;
    }
    if std::env::args().any(|arg| arg == "checkpoints") {
        checkpoints::run();
        return;
    }
    println!(
        "account={} claim={} request={} delivery={} notice={} run_handle={}",
        size_of::<AccountPlan>(),
        size_of::<ClaimPlan>(),
        size_of::<RequestPlan>(),
        size_of::<DeliveryPlan>(),
        size_of::<NoticePlan>(),
        size_of::<SettlementRun<'_>>()
    );
    for n in [1_000, 100_000, 1_000_000] {
        for case in [
            Case::Dormant,
            Case::Unissued,
            Case::Plain,
            Case::Sparse,
            Case::Serial,
            Case::Shuffled,
            Case::Backlog,
            Case::Burst,
            Case::Permuted,
            Case::Gaps,
            Case::Refused,
            Case::Wide,
            Case::Scatter,
            Case::Mixed,
            Case::Thin,
            Case::Rejected,
            Case::Gather,
        ] {
            benchmark(case, n);
        }
    }
}
