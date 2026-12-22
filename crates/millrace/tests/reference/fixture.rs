use std::hint::black_box;
use std::time::{Duration, Instant};

use millrace_backend::{Backend, BatchInputs, EvalError, Selection};
use millrace_numerics::{ArithmeticError, Rational};

use super::cases::{Results, WIDTHS, fixture};
use super::{ScalarBackend, backends, fund, fund_plan, target};

fn check_rebalance(backend: &dyn Backend) {
    let plan = fund_plan();
    let prepared = backend.prepare(&plan, target(13)).unwrap();
    let (p, expected) = fixture(13);
    let columns = p.columns(&plan);
    let mut worker = prepared.create_worker();
    for selection in [
        Selection::Dense {
            start: 0,
            count: 13,
        },
        Selection::Sparse(&[7, 4, 3, 5, 0, 12]),
        Selection::Dense { start: 4, count: 1 },
        Selection::Sparse(&[]),
    ] {
        let inputs = BatchInputs {
            instances: &p.ids,
            columns: &columns,
            selection,
        };
        let mut results = Results::new(14);
        results.evaluate(&mut *worker, inputs).unwrap();
        results.check(&expected, selection);
        assert!(
            results.lots[selection.lane_count()..]
                .iter()
                .all(|&n| n == -1)
        );
    }
}

#[test]
fn all_13_decisions_and_reordered_thresholds() {
    for backend in backends() {
        check_rebalance(backend);
    }
}

#[test]
fn closed_venue_skips_overflowing_cost_and_preserves_sub_ore_adjustment() {
    for backend in backends() {
        check_closed_venue(backend);
    }
}

fn check_closed_venue(backend: &dyn Backend) {
    let plan = fund_plan();
    let prepared = backend.prepare(&plan, target(1)).unwrap();
    let (mut p, _) = fixture(1);
    p.open[0] = false;
    p.price[0] = i64::MAX;
    p.lot_size[0] = 2;
    p.returns[0] = Rational::new(1, 2_400_000).unwrap();
    let mut results = Results::new(1);
    results
        .evaluate(
            &mut *prepared.create_worker(),
            BatchInputs {
                instances: &p.ids,
                columns: &p.columns(&plan),
                selection: Selection::Sparse(&[0]),
            },
        )
        .unwrap();
    assert_eq!(results.adjustment, [Rational::new(1, 2).unwrap()]);
    assert_eq!(results.lots, [0]);
    assert_eq!(results.shares, [0]);
}

#[test]
#[ignore = "release measurement, run explicitly"]
fn measure_blocks() {
    let plan = fund_plan();
    let count = 13 * 2048;
    let (p, expected) = fixture(count);
    let columns = p.columns(&plan);
    let reverse: Vec<_> = (0..count).rev().collect();
    // Coprime to 13 * 2048. Visit each row once with a non-contiguous gather.
    let strided: Vec<_> = (0..count).map(|i| i * 4099 % count).collect();
    for (label, backend) in ["scalar", "vm"].into_iter().zip(backends()) {
        for width in WIDTHS {
            let start = Instant::now();
            let prepared = backend.prepare(&plan, target(width)).unwrap();
            let prep = start.elapsed();
            let start = Instant::now();
            let mut worker = prepared.create_worker();
            let init = start.elapsed();
            let mut results = Results::new(width);
            for (pattern, indices) in [
                ("dense", None),
                ("reverse", Some(&reverse)),
                ("strided", Some(&strided)),
            ] {
                let mut sweep = || {
                    let mut elapsed = Duration::ZERO;
                    for start in (0..count).step_by(width) {
                        let selection = if let Some(rows) = indices {
                            Selection::Sparse(&rows[start..start + width])
                        } else {
                            Selection::Dense {
                                start,
                                count: width,
                            }
                        };
                        let batch = BatchInputs {
                            instances: &p.ids,
                            columns: &columns,
                            selection,
                        };
                        let now = Instant::now();
                        results.evaluate(&mut *worker, black_box(batch)).unwrap();
                        elapsed += now.elapsed();
                        results.check(&expected, selection);
                    }
                    elapsed.as_secs_f64() * 1e9 / count as f64
                };
                sweep();
                let mut times = [0.; 7];
                for sample in &mut times {
                    *sample = sweep();
                }
                times.sort_by(f64::total_cmp);
                println!(
                    "{label} {width} {pattern} prep {prep:?} worker {init:?} scratch {} B ns/row {times:.1?}",
                    prepared.scratch_layout().bytes
                );
            }
        }
    }
}

#[test]
#[ignore = "release measurement, run explicitly"]
fn measure_blocks_with_late_fault() {
    let plan = fund_plan();
    for width in WIDTHS {
        let (mut p, _) = fixture(width);
        let last = width - 1;
        p.open[last] = true;
        p.price[last] = i64::MAX;
        p.lot_size[last] = 2;
        let columns = p.columns(&plan);
        let batch = BatchInputs {
            instances: &p.ids,
            columns: &columns,
            selection: Selection::Dense {
                start: 0,
                count: width,
            },
        };
        let expected = Err(EvalError::Arithmetic {
            instance: p.ids[last],
            root: fund::OUTPUTS[1],
            expression: fund::COST,
            reason: ArithmeticError::Overflow,
        });
        for (label, backend) in ["scalar", "vm"].into_iter().zip(backends()) {
            let prepared = backend.prepare(&plan, target(width)).unwrap();
            let mut worker = prepared.create_worker();
            let untouched = Results::new(width);
            let mut results = untouched.clone();
            let mut sweep = || {
                let mut elapsed = Duration::ZERO;
                let calls = 26_624 / width;
                for _ in 0..calls {
                    let start = Instant::now();
                    let status = results.evaluate(&mut *worker, black_box(batch));
                    elapsed += start.elapsed();
                    assert_eq!(status, expected);
                    assert_eq!(results, untouched);
                }
                elapsed.as_secs_f64() * 1e6 / calls as f64
            };
            sweep();
            let mut times = [0.; 7];
            for sample in &mut times {
                *sample = sweep();
            }
            times.sort_by(f64::total_cmp);
            println!("{label} {width} last-lane rejection us/call {times:.1?}");
        }
    }
}

#[test]
#[ignore = "release measurement, run explicitly"]
fn measure_reference() {
    let plan = fund_plan();
    for count in [1_000, 10_000, 100_000, 1_000_000] {
        let (p, expected) = fixture(count);
        let columns = p.columns(&plan);
        let batch = BatchInputs {
            instances: &p.ids,
            columns: &columns,
            selection: Selection::Dense { start: 0, count },
        };
        let mut results = Results::new(count);
        let start = Instant::now();
        let prepared = ScalarBackend.prepare(&plan, target(count)).unwrap();
        let prep = start.elapsed();
        let start = Instant::now();
        let mut worker = prepared.create_worker();
        let init = start.elapsed();
        results.evaluate(&mut *worker, batch).unwrap();
        results.check(&expected, batch.selection);
        let mut samples = [0.; 7];
        for time in &mut samples {
            let start = Instant::now();
            results.evaluate(&mut *worker, black_box(batch)).unwrap();
            *time = start.elapsed().as_secs_f64() * 1e9 / count as f64;
            results.check(&expected, batch.selection);
        }
        samples.sort_by(f64::total_cmp);
        println!(
            "{count}: prep {prep:?}, worker {init:?}, scratch {} B, ns/row {samples:.1?}",
            prepared.scratch_layout().bytes
        );
    }
}
