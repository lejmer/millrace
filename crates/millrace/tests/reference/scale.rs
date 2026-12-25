//! Release probe for dense decisions and fixed sparse work at growing N.
use millrace::{RESULT_VERSION, project_results};
use std::hint::black_box;
use std::time::Instant;

use super::{VM, cases::fixture, fund_plan, runtime::check, target};
use millrace::{PreparedModel, Selection};

#[test]
#[ignore = "release measurement, run explicitly"]
fn measure_population() {
    let plan = fund_plan();

    for width in [64, 256, 1024] {
        let model = PreparedModel::prepare(&plan, &VM, target(width)).unwrap();

        println!("width {width} scratch {:?}", model.scratch_layout());

        for n in [1_000, 10_000, 100_000, 1_000_000] {
            let (p, expected) = fixture(n);

            let ids = p.ids.clone();
            let start = Instant::now();
            let mut run = p.start(&model, n);
            let init = start.elapsed();
            let mut rows = [0; 17];
            let mut seq = 0;

            for sparse in [false, true] {
                let calls = if sparse {
                    256
                } else {
                    (10_000 / n).max(1)
                };

                let mut sweep = || {
                    let start = Instant::now();

                    for _ in 0..calls {
                        let selection = if sparse {
                            for (i, row) in rows.iter_mut().enumerate() {
                                *row = n - 1 - i * 59;
                            }

                            Selection::Sparse(black_box(&rows))
                        } else {
                            Selection::Dense { start: 0, count: n }
                        };

                        black_box(run.activate(selection).unwrap());
                        seq += 1;
                    }

                    let us = start.elapsed().as_secs_f64() * 1e6 / calls as f64;

                    let selection = if sparse {
                        Selection::Sparse(&rows)
                    } else {
                        Selection::Dense { start: 0, count: n }
                    };

                    check(run.latest().unwrap(), seq, &ids, &expected, selection);

                    us
                };

                sweep();

                let mut times = [0.; 5];

                for t in &mut times {
                    *t = sweep();
                }

                times.sort_by(f64::total_cmp);
                println!("{width} {n} sparse={sparse} startup={init:?} us {times:.2?}");
            }
        }
    }
}

#[test]
#[ignore = "release measurement, run explicitly"]
fn measure_observation() {
    fn sample(label: &str, mut work: impl FnMut()) {
        let mut ns = [0u128; 1001];

        for t in &mut ns {
            let start = Instant::now();

            work();
            *t = start.elapsed().as_nanos();
        }

        let sorted = &mut ns[1..];

        sorted.sort_unstable();

        println!(
            "{label} ns min/median/p99/max {} {} {} {}",
            sorted[0], sorted[499], sorted[989], sorted[999]
        );
    }

    let plan = fund_plan();
    let model = PreparedModel::prepare(&plan, &VM, target(256)).unwrap();

    let (p, _) = fixture(65_536);

    let mut run = p.start(&model, 65_536);

    run.activate(Selection::Dense { start: 0, count: 65_536 }).unwrap();

    sample("view", || {
        let view = project_results(black_box(&run), RESULT_VERSION).unwrap();

        for output in view.outputs() {
            black_box(output);
        }
    });

    let view = project_results(&run, RESULT_VERSION).unwrap();

    for position in [6, 7, 8] {
        let decision = view.explain(position).unwrap();
        let mut out = Vec::new();

        decision.write_json(&mut out).unwrap();
        println!("position {position} bytes {}", out.len());

        sample("explain", || {
            black_box(view.explain(black_box(position)).unwrap());
        });

        sample("export", || {
            out.clear();
            decision.write_json(&mut out).unwrap();
            black_box(&out);
        });
    }
}
