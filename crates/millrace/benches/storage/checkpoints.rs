//! Run with cargo bench -p millrace --bench storage -- checkpoints.
use std::hint::black_box;
use std::time::Instant;

use millrace::{
    Checkpoint, OpeningBalances, ReplayContext, ReplayRevision, ReplayRun, compile_settlement,
};
use stats_alloc::{Region, Stats};

use super::{ALLOCATOR, Case, NOTICE, POLICY};

fn measure<T>(op: impl FnOnce() -> T) -> (T, Stats, f64) {
    let region = Region::new(ALLOCATOR);
    let clock = Instant::now();
    let value = black_box(op());
    let us = clock.elapsed().as_secs_f64() * 1e6;
    (value, region.change(), us)
}

fn advance(run: &mut ReplayRun<'_>, through: u64) -> (usize, usize) {
    let mut requests = 0;
    let mut notices = 0;
    while let Some(attempt) = run.stage_next(through).unwrap() {
        let batch = attempt.commit().unwrap();
        for outcome in batch.outcomes() {
            black_box(outcome);
            requests += 1;
        }
        for item in batch.inbox(POLICY, NOTICE) {
            black_box(item);
            notices += 1;
        }
    }
    (requests, notices)
}

fn samples<const RUNS: usize>(
    context: ReplayContext<'_>,
    parent: &ReplayRun<'_>,
    expected: (usize, usize),
    end: &Checkpoint,
) {
    let mut times = [[0.; 7]; 5];
    let mut counts = None;
    for sample in 0..=7 {
        let region = Region::new(ALLOCATOR);
        let (snapshot, save, capture) = measure(|| parent.checkpoint());
        let (loaded, read, parse) =
            measure(|| Checkpoint::from_bytes(snapshot.as_bytes()).unwrap());
        let (mut runs, init, rebuild) =
            measure(|| std::array::from_fn::<_, RUNS, _>(|_| context.restore(&loaded, 0).unwrap()));
        for run in &runs {
            assert_eq!(run.settlement().pending(), parent.settlement().pending());
            assert_eq!(
                run.settlement().next_instant(),
                parent.settlement().next_instant()
            );
            assert_eq!(run.checkpoint().as_bytes(), snapshot.as_bytes());
        }
        let (_, live, continuation) = measure(|| {
            for run in &mut runs {
                assert_eq!(advance(run, u64::MAX), expected);
            }
        });
        assert_eq!(live, Stats::default());
        for run in &runs {
            assert_eq!(run.checkpoint().as_bytes(), end.as_bytes());
        }
        let (_, _, teardown) = measure(|| drop(runs));
        if sample == 0 {
            println!(
                "runs={RUNS} bytes={} capture={save:?} parse={read:?} reconstruction={init:?}",
                snapshot.as_bytes().len()
            );
            counts = Some((save, read, init));
        } else {
            assert_eq!(counts, Some((save, read, init)));
            for (phase, time) in
                times
                    .iter_mut()
                    .zip([capture, parse, rebuild, continuation, teardown])
            {
                phase[sample - 1] = time;
            }
        }
        drop((loaded, snapshot));
        let traffic = region.change();
        assert_eq!(traffic.bytes_allocated, traffic.bytes_deallocated);
    }
    for (phase, mut values) in ["capture", "parse", "rebuild", "continue", "drop"]
        .into_iter()
        .zip(times)
    {
        values.sort_by(f64::total_cmp);
        println!("{phase}_us={values:.2?}");
    }
}

pub(super) fn run() {
    for n in [1_000, 100_000, 1_000_000] {
        for case in [
            Case::Dormant,
            Case::Gaps,
            Case::Sparse,
            Case::Backlog,
            Case::Wide,
        ] {
            let model = case.build(n);
            let plan = compile_settlement(model.as_ir()).unwrap();
            let ledger = model.as_ir().ledger.as_ref().unwrap();
            let opening = OpeningBalances::bind(&plan, ledger.currency, ledger.openings()).unwrap();
            drop(model);
            let (context, setup, binding) = measure(|| {
                ReplayContext::new(
                    ReplayRevision {
                        model: 1,
                        calendar: 1,
                        data: 1,
                    },
                    &opening,
                    None,
                )
                .unwrap()
            });
            assert_eq!(setup, Stats::default());
            let mut parent = context.start(1, 0).unwrap();
            let cut = if case == Case::Backlog {
                2 * n - 1
            } else {
                n - 1
            };
            let (prefix, traffic, prefix_time) = measure(|| advance(&mut parent, cut));
            assert_eq!(traffic, Stats::default());
            let mut reference = context.start(1, 0).unwrap();
            let total = advance(&mut reference, u64::MAX);
            assert_eq!(
                total,
                (case.requests(n) as usize, case.pressure(n).2 as usize)
            );
            let expected = (total.0 - prefix.0, total.1 - prefix.1);
            let end = reference.checkpoint();
            drop(reference);
            println!(
                "{case:?} n={n} bind_us={binding:.2} prefix_us={prefix_time:.2} commits={} pending={}",
                parent.settlement().sequence(),
                parent.settlement().pending()
            );
            samples::<1>(context, &parent, expected, &end);
            if n == 100_000 {
                samples::<8>(context, &parent, expected, &end);
            }
        }
    }
}

/// Separate the cost of checking independently lowered routes from
/// the shared-plan shortcut. Both histories stop before disclosure.
pub(super) fn comparisons() {
    for n in [1_000, 100_000] {
        for case in [Case::Backlog, Case::Refused] {
            let model = case.build(n);
            let plans = [0, 1].map(|_| compile_settlement(model.as_ir()).unwrap());
            let ledger = model.as_ir().ledger.as_ref().unwrap();
            let openings = plans.each_ref().map(|plan| {
                OpeningBalances::bind(plan, ledger.currency, ledger.openings()).unwrap()
            });
            drop(model);
            let contexts = openings.each_ref().map(|o| {
                ReplayContext::new(
                    ReplayRevision {
                        model: 1,
                        calendar: 1,
                        data: 1,
                    },
                    o,
                    None,
                )
                .unwrap()
            });
            let runs = contexts.map(|context| {
                let mut run = context.start(1, 0).unwrap();
                let (counts, traffic, _) = measure(|| advance(&mut run, 2 * n - 1));
                assert_eq!(traffic, Stats::default());
                assert_eq!(counts, (n as usize, 0));
                assert_eq!(
                    run.settlement().pending(),
                    if case == Case::Backlog { n as usize } else { 0 }
                );
                run
            });
            assert_eq!(
                runs[0].checkpoint().as_bytes(),
                runs[1].checkpoint().as_bytes()
            );
            let mut times = [[0.; 7]; 2];
            let mut traffic = None;
            for pass in 0..8 {
                for j in 0..2 {
                    let i = (j + pass) % 2;
                    let (diff, stats, us) = measure(|| runs[0].first_divergence(&runs[i]).unwrap());
                    assert!(diff.is_none());
                    assert_eq!(*traffic.get_or_insert(stats), stats);
                    assert_eq!(stats.bytes_allocated, stats.bytes_deallocated);
                    if pass != 0 {
                        times[i][pass - 1] = us;
                    }
                }
            }
            for row in &mut times {
                row.sort_by(f64::total_cmp);
            }
            println!(
                "{case:?} n={n} shared_us={:.2?} separate_us={:.2?} {:?}",
                times[0],
                times[1],
                traffic.unwrap()
            );
        }
    }
}
