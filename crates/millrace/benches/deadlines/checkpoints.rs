use super::{ALLOCATOR, AMOUNT, CASH, CHECKER, DUE, FUND, NOTICE, POLICY, SHORTFALL, at, scenario};
use millrace::{
    Checkpoint, Column, ColumnData, ColumnId, NumericalBinding, OpeningBalances, PreparedModel,
    ReplayContext, ReplayRevision, ScalarValue, Selection,
};
use stats_alloc::{Region, Stats};
use std::hint::black_box;
use std::time::Instant;

pub(super) fn measure(opening: &OpeningBalances<'_>, model: &PreparedModel<'_>, n: u64) {
    let columns = [CASH, AMOUNT].map(|id| (ColumnId(id.0), ColumnData::Integer(Box::new([0]))));
    let clock = Instant::now();
    let context = ReplayContext::new(
        ReplayRevision {
            model: 1,
            calendar: 1,
            data: 1,
        },
        opening,
        Some(NumericalBinding {
            model,
            columns: &columns,
            instances: &[CHECKER],
            capacity: 1,
        }),
    );
    println!("recording n={n} bind={:?}", clock.elapsed());
    let mut samples = [[0.; 7]; 5];
    for pass in 0..=7 {
        let all = Region::new(ALLOCATOR);
        let mut run = context.start(1, n as usize * 46).unwrap();
        let init = all.change();
        let region = Region::new(ALLOCATOR);
        let clock = Instant::now();
        let mut notices = 0;
        for i in 0..n {
            let mut attempt = run.stage_next(u64::MAX).unwrap().unwrap();
            let mail = attempt.pending().inbox(CHECKER, DUE).next().unwrap();
            let cash = attempt.pending().balance(CHECKER, FUND).unwrap();
            let due = scenario::amount(&mail);
            attempt
                .edit(ColumnId(CASH.0), 0, ScalarValue::Integer(cash))
                .unwrap();
            attempt
                .edit(ColumnId(AMOUNT.0), 0, ScalarValue::Integer(due))
                .unwrap();
            let (batch, result) = attempt
                .commit_checked(Selection::Dense { start: 0, count: 1 })
                .unwrap();
            assert_eq!(batch.instant(), at(i));
            assert_eq!(batch.sequence(), i + 1);
            assert_eq!(batch.outcomes().len(), usize::from(i == n / 2));
            notices += batch.inbox(POLICY, NOTICE).len();
            let expected = if i <= n / 2 { 6000 } else { 11000 };
            assert_eq!(cash, expected);
            assert_eq!(due, 10_000 + (i % 2001) as i64);
            assert!(
                matches!(result.column(SHORTFALL),Some(Column::Integer([gap])) if *gap==(due-expected).max(0))
            );
            assert_eq!(result.instances(), [CHECKER]);
            assert_eq!(result.sequence(), i + 1);
            assert!(
                matches!(result.input(ColumnId(CASH.0)),Some(Column::Integer([v])) if *v==cash)
            );
            assert!(
                matches!(result.input(ColumnId(AMOUNT.0)),Some(Column::Integer([v])) if *v==due)
            );
            black_box(result);
        }
        let hot = clock.elapsed().as_secs_f64() * 1e9 / n as f64;
        assert_eq!(region.change(), Stats::default());
        assert_eq!((notices, run.settlement().pending()), (1, 0));
        let capture = Region::new(ALLOCATOR);
        let clock = Instant::now();
        let saved = run.checkpoint();
        let save = clock.elapsed().as_secs_f64() * 1e6;
        let traffic = capture.change();
        let clock = Instant::now();
        let loaded = Checkpoint::from_bytes(saved.as_bytes()).unwrap();
        let load = clock.elapsed().as_secs_f64() * 1e6;
        let restore = Region::new(ALLOCATOR);
        let clock = Instant::now();
        let resumed = context.restore(&loaded, 0).unwrap();
        let rebuild = clock.elapsed().as_secs_f64() * 1e6;
        let setup = restore.change();
        let clock = Instant::now();
        assert_eq!(resumed.first_divergence(&run).unwrap(), None);
        let compare = clock.elapsed().as_secs_f64() * 1e6;
        assert_eq!(resumed.checkpoint().as_bytes(), saved.as_bytes());
        if pass == 0 {
            println!(
                "checkpoint bytes={} init={init:?} capture={traffic:?} restore={setup:?}",
                saved.as_bytes().len()
            );
        } else {
            for (row, v) in samples.iter_mut().zip([hot, save, load, rebuild, compare]) {
                row[pass - 1] = v;
            }
        }
        drop((loaded, resumed, run, saved));
        let total = all.change();
        assert_eq!(total.bytes_allocated, total.bytes_deallocated);
    }
    for (name, mut row) in [
        "record_ns",
        "capture_us",
        "parse_us",
        "rebuild_us",
        "compare_us",
    ]
    .into_iter()
    .zip(samples)
    {
        row.sort_by(f64::total_cmp);
        println!("{name}={row:.2?}");
    }
}
