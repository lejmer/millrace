//! Fixed calendar and inbox costs, independent of ledger work.
use std::alloc::System;
use std::hint::black_box;
use std::time::Instant;

use millrace::{
    ClaimId, DeliveryId, DeliveryIr, EventPayload, EventQueue, EventType, InboxId, InboxIr, InboxPolicy, InstanceId,
    LogicalInstant, ModelBuilder, OccurrenceId, OccurrenceIr, SchedulePlan, compile_schedule,
};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, Stats, StatsAlloc};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const SOURCE: InstanceId = InstanceId(8);
const TARGET: InstanceId = InstanceId(9);
const INBOX: InboxId = InboxId(1);

fn calendar(count: u64, width: u64) -> ModelBuilder {
    let mut model = ModelBuilder::new();

    model
        .declare_inbox(
            INBOX,
            InboxIr {
                recipient: TARGET,
                sources: [SOURCE].into(),
                payload: EventType::Claim,
                policy: InboxPolicy::Collect,
            },
        )
        .unwrap();

    // Insert in reverse time order. IDs are independent of time priority.
    for i in 0..count {
        let index = count - 1 - i;

        let at = LogicalInstant {
            second: index / width / 2,
            batch: ((index / width) % 2) as u64,
        };

        let occurrence = OccurrenceId(i);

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

    model
}

fn drain(plan: &SchedulePlan, first_only: bool) -> (u64, usize) {
    let mut queue = EventQueue::new(plan);
    let mut visited = 0;

    while let Some(stage) = queue.stage_next(u64::MAX) {
        let due = stage.inbox(TARGET, INBOX);

        visited += due.len();
        black_box(due);
        black_box(stage.commit());

        if first_only {
            break;
        }
    }

    (queue.sequence(), visited)
}

fn main() {
    println!("queue handle {} B", size_of::<EventQueue<'_>>());

    for depth in [1_000u64, 10_000, 100_000] {
        for width in [1u64, 32] {
            let model = calendar(depth, width);
            let construction = Region::new(ALLOCATOR);
            let start = Instant::now();
            let plan = compile_schedule(model.as_ir()).unwrap();
            let elapsed = start.elapsed();
            let traffic = construction.change();

            println!(
                "N {depth} width {width} compile {elapsed:?} plan {} B {traffic:?}",
                plan.allocated_bytes()
            );

            for first in [false, true] {
                let expected = if first {
                    (1, width as usize)
                } else {
                    (depth.div_ceil(width), depth as usize)
                };

                assert_eq!(drain(&plan, first), expected);

                let rounds = if first {
                    100_000
                } else {
                    1_000_000 / depth
                };

                let mut samples = [0.; 7];
                let region = Region::new(ALLOCATOR);

                for sample in &mut samples {
                    let start = Instant::now();

                    for _ in 0..rounds {
                        assert_eq!(drain(black_box(&plan), first), expected);
                    }

                    *sample = start.elapsed().as_secs_f64() * 1e9 / (rounds * expected.0) as f64;
                }

                assert_eq!(region.change(), Stats::default());
                samples.sort_by(f64::total_cmp);
                println!("first={first} ns/batch {samples:.2?}");
            }

            let mut queue = EventQueue::new(&plan);
            let region = Region::new(ALLOCATOR);

            while queue.pending() != 0 {
                {
                    let aborted = queue.stage_next(u64::MAX).unwrap();

                    black_box(aborted.inbox(TARGET, INBOX));
                }

                let published = queue.stage_next(u64::MAX).unwrap().commit();
                let inbox = queue.inbox(TARGET, INBOX);

                assert_eq!(inbox.len(), depth as usize - queue.pending());
                assert_eq!(inbox.last(), published.inbox(TARGET, INBOX).last());
            }

            assert_eq!(region.change(), Stats::default());
        }
    }
}
