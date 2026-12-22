//! Shared acceptance data. Expected columns stay outside the batch views.

use super::{adapter::ScalarBackend, fund};
use millrace::{BindingSource, ColumnId, ExecutionPlan, InstanceId, compile_outputs};
use millrace_backend::{
    Backend, BatchInputs, Column, Destination, EvalError, InputColumn, KernelWorker, OutputColumn,
    Selection, Target,
};
use millrace_numerics::Rational;
use millrace_vm::BytecodeBackend;

pub(super) const WIDTHS: [usize; 5] = [64, 128, 256, 512, 1024];
pub(super) const VM: BytecodeBackend = BytecodeBackend {
    instruction_limit: 100_000,
};

pub(super) fn backends() -> [&'static dyn Backend; 2] {
    [&ScalarBackend, &VM]
}

pub(super) fn target(width: usize) -> Target {
    Target {
        max_lanes: width.try_into().unwrap(),
    }
}

pub(super) fn fund_plan() -> ExecutionPlan {
    let model = fund::build_model().unwrap();
    compile_outputs(model.as_ir(), &fund::OUTPUTS).unwrap()
}

#[derive(Clone, Default)]
pub(super) struct Population {
    pub(super) ids: Vec<InstanceId>,
    pub(super) wealth: Vec<i64>,
    pub(super) a: Vec<Rational>,
    pub(super) b: Vec<Rational>,
    pub(super) returns: Vec<Rational>,
    pub(super) price: Vec<i64>,
    pub(super) lot_size: Vec<i64>,
    pub(super) open: Vec<bool>,
}

pub(super) struct Expected {
    pub(super) case: &'static str,
    pub(super) adjustment: Rational,
    pub(super) lots: i64,
    pub(super) shares: i64,
}

pub(super) fn fixture(count: usize) -> (Population, Vec<Expected>) {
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
    // Deliberately use declaration order, independent of plan slot order.
    pub(super) fn start<'a>(
        self,
        model: &'a millrace::PreparedModel<'_>,
        capacity: usize,
    ) -> millrace::Simulation<'a> {
        use millrace::ColumnData::{Boolean, Integer, Rational};
        model
            .start(
                self.ids,
                [
                    (ColumnId(1), Integer(self.wealth.into())),
                    (ColumnId(2), Rational(self.a.into())),
                    (ColumnId(3), Rational(self.b.into())),
                    (ColumnId(4), Rational(self.returns.into())),
                    (ColumnId(5), Integer(self.price.into())),
                    (ColumnId(6), Integer(self.lot_size.into())),
                    (ColumnId(7), Boolean(self.open.into())),
                ],
                capacity,
            )
            .unwrap()
    }

    pub(super) fn columns(&self, plan: &ExecutionPlan) -> Vec<InputColumn<'_>> {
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Results {
    pub(super) adjustment: Vec<Rational>,
    pub(super) lots: Vec<i64>,
    pub(super) shares: Vec<i64>,
}

impl Results {
    pub(super) fn new(count: usize) -> Self {
        Self {
            adjustment: vec![0.into(); count],
            lots: vec![-1; count],
            shares: vec![-1; count],
        }
    }

    pub(super) fn evaluate(
        &mut self,
        worker: &mut dyn KernelWorker,
        inputs: BatchInputs<'_>,
    ) -> Result<(), EvalError> {
        let [adjustment, lots, shares] = fund::OUTPUTS;
        worker.evaluate(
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
    }

    pub(super) fn check(&self, expected: &[Expected], selection: Selection<'_>) {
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
