use std::hint::black_box;
use std::time::{Duration, Instant};

use millrace::{BindingSource, ColumnId, ExecutionPlan, InstanceId};
use millrace_backend::{
    Backend, BatchInputs, Column, Destination, InputColumn, KernelWorker, OutputColumn, Selection,
};
use millrace_numerics::Rational;

use super::{ScalarBackend, backends, fund, fund_plan, target};

#[derive(Default)]
struct Population {
    ids: Vec<InstanceId>,
    wealth: Vec<i64>,
    a: Vec<Rational>,
    b: Vec<Rational>,
    returns: Vec<Rational>,
    price: Vec<i64>,
    lot_size: Vec<i64>,
    open: Vec<bool>,
}

struct Expected {
    case: &'static str,
    adjustment: Rational,
    lots: i64,
    shares: i64,
}

fn fixture(count: usize) -> (Population, Vec<Expected>) {
    let mut population = Population::default();
    let mut expected = Vec::new();
    let rows = include_str!("../../../../docs/fixtures/rebalance.csv")
        .lines()
        .skip(1);
    assert_eq!(rows.clone().count(), 13);
    let parsed: Vec<Vec<_>> = rows.map(|line| line.split(',').collect()).collect();
    for (i, fields) in parsed.iter().cycle().take(count).enumerate() {
        let n = |index: usize| fields[index].parse::<i64>().unwrap();
        population.ids.push(InstanceId(1000 + i as u64));
        population.wealth.push(n(1));
        population.a.push(Rational::new(n(2), 10000).unwrap());
        population.b.push(Rational::new(n(3), 10000).unwrap());
        population.returns.push(Rational::new(n(4), n(5)).unwrap());
        population.price.push(n(6));
        population.lot_size.push(n(7));
        population.open.push(fields[8].parse().unwrap());
        expected.push(Expected {
            case: fields[0],
            adjustment: n(9).into(),
            lots: n(10),
            shares: n(11),
        });
    }
    (population, expected)
}

impl Population {
    fn columns(&self, plan: &ExecutionPlan) -> Vec<InputColumn<'_>> {
        plan.inputs()
            .iter()
            .filter_map(|input| {
                let BindingSource::Column(id) = input.binding.source else {
                    return None;
                };
                let values = match id {
                    ColumnId(1) => Column::Integer(&self.wealth),
                    ColumnId(2) => Column::Rational(&self.a),
                    ColumnId(3) => Column::Rational(&self.b),
                    ColumnId(4) => Column::Rational(&self.returns),
                    ColumnId(5) => Column::Integer(&self.price),
                    ColumnId(6) => Column::Integer(&self.lot_size),
                    ColumnId(7) => Column::Boolean(&self.open),
                    _ => panic!("unexpected {id:?}"),
                };
                Some(InputColumn { id, values })
            })
            .collect()
    }
}

struct Results {
    adjustment: Vec<Rational>,
    lots: Vec<i64>,
    shares: Vec<i64>,
}

impl Results {
    fn new(count: usize) -> Self {
        Self {
            adjustment: vec![0.into(); count],
            lots: vec![-1; count],
            shares: vec![-1; count],
        }
    }

    fn evaluate(&mut self, worker: &mut dyn KernelWorker, inputs: BatchInputs<'_>) {
        let [adjustment, lots, shares] = fund::OUTPUTS;
        worker
            .evaluate(
                inputs,
                &mut [
                    OutputColumn {
                        root: adjustment,
                        values: Destination::Rational(&mut self.adjustment),
                    },
                    OutputColumn {
                        root: lots,
                        values: Destination::Integer(&mut self.lots),
                    },
                    OutputColumn {
                        root: shares,
                        values: Destination::Integer(&mut self.shares),
                    },
                ],
            )
            .unwrap();
    }

    fn check(&self, expected: &[Expected], selection: Selection<'_>) {
        for lane in 0..selection.lane_count() {
            let e = &expected[selection.row(lane).unwrap()];
            assert_eq!(
                (self.adjustment[lane], self.lots[lane], self.shares[lane]),
                (e.adjustment, e.lots, e.shares),
                "{}",
                e.case
            );
        }
    }
}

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
        results.evaluate(&mut *worker, inputs);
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
    results.evaluate(
        &mut *prepared.create_worker(),
        BatchInputs {
            instances: &p.ids,
            columns: &p.columns(&plan),
            selection: Selection::Sparse(&[0]),
        },
    );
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
    for (label, backend) in ["scalar", "vm"].into_iter().zip(backends()) {
        for width in [64, 128, 256, 512, 1024] {
            let start = Instant::now();
            let prepared = backend.prepare(&plan, target(width)).unwrap();
            let prep = start.elapsed();
            let start = Instant::now();
            let mut worker = prepared.create_worker();
            let init = start.elapsed();
            let mut results = Results::new(width);
            for sparse in [false, true] {
                let mut sweep = || {
                    let mut elapsed = Duration::ZERO;
                    for start in (0..count).step_by(width) {
                        let selection = if sparse {
                            Selection::Sparse(&reverse[start..start + width])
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
                        results.evaluate(&mut *worker, black_box(batch));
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
                    "{label} {width} sparse={sparse} prep {prep:?} worker {init:?} scratch {} B ns/row {times:.1?}",
                    prepared.scratch_layout().bytes
                );
            }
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
        results.evaluate(&mut *worker, batch);
        results.check(&expected, batch.selection);
        let mut samples = [0.; 7];
        for time in &mut samples {
            let start = Instant::now();
            results.evaluate(&mut *worker, black_box(batch));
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
