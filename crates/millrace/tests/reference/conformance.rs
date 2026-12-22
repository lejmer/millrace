//! Compare both adapters to independent answers after repartitioning the same rows.

use millrace::{
    AssumptionId, AssumptionRef, BinaryOperator, ExecutionPlan, InputDomainError, InstanceId,
    PlanOperand, PlanOperation,
};
use millrace_backend::{BatchInputs, EvalError, Selection};
use millrace_numerics::{ArithmeticError, Rational};

use super::cases::{Expected, Population, Results, WIDTHS, fixture};
use super::{backends, fund, fund_plan, target};

fn widths() -> impl Iterator<Item = usize> {
    [1, 63, 65].into_iter().chain(WIDTHS)
}

fn check_partitions(p: &Population, expected: &[Expected]) {
    let plan = fund_plan();
    let columns = p.columns(&plan);
    // Visit every row backwards, then request the same instance twice.
    let rows: Vec<_> = (0..p.ids.len()).rev().chain([3, 3]).collect();
    for width in widths() {
        for backend in backends() {
            let model = millrace::PreparedModel::prepare(&plan, backend, target(width)).unwrap();
            let mut run = p.clone().start(&model, rows.len());
            for (index, selection) in [
                Selection::Dense {
                    start: 0,
                    count: p.ids.len(),
                },
                Selection::Sparse(&rows),
                Selection::Sparse(&[]),
                Selection::Dense { start: 4, count: 1 },
                Selection::Dense {
                    start: 1,
                    count: p.ids.len() - 1,
                },
            ]
            .into_iter()
            .enumerate()
            {
                let batch = run.activate(selection).unwrap();
                super::runtime::check(batch, index as u64 + 1, &p.ids, expected, selection);
            }
        }
        let [scalar, vm] = backends().map(|backend| backend.prepare(&plan, target(width)).unwrap());
        let mut workers = [scalar.create_worker(), vm.create_worker()];
        let mut check = |selection: Selection<'_>| {
            let inputs = BatchInputs {
                instances: &p.ids,
                columns: &columns,
                selection,
            };
            let mut outputs = [Results::new(width + 1), Results::new(width + 1)];
            for (worker, out) in workers.iter_mut().zip(&mut outputs) {
                out.adjustment.fill((-99).into());
                out.evaluate(&mut **worker, inputs).unwrap();
                out.check(expected, selection);
                let end = selection.lane_count();
                assert!(out.adjustment[end..].iter().all(|&x| x == (-99).into()));
                assert!(
                    out.lots[end..]
                        .iter()
                        .chain(&out.shares[end..])
                        .all(|&x| x == -1)
                );
            }
            assert_eq!(outputs[0], outputs[1], "width {width}, {selection:?}");
        };
        for start in (0..p.ids.len()).step_by(width) {
            check(Selection::Dense {
                start,
                count: width.min(p.ids.len() - start),
            });
        }
        check(Selection::Sparse(&[]));
        for chunk in rows.chunks(width) {
            check(Selection::Sparse(chunk));
        }
        check(Selection::Dense { start: 0, count: 0 });
        check(Selection::Dense { start: 4, count: 1 });
    }
}

#[test]
fn same_csv_decisions_across_partitions_and_repeated_selections() {
    let (p, expected) = fixture(2_057);
    check_partitions(&p, &expected);
}

#[test]
fn exact_half_ore_neighbours_of_multiple_lot_boundaries() {
    let mut p = Population::default();
    let mut expected = Vec::new();
    // With these holdings the exact adjustment is 1,200,000 ore
    // times A's return. Choose returns by inverting that identity.
    for grid in [1, 2, 7] {
        for boundary in [1, 2, 9] {
            for offset in [-1, 0, 1] {
                for open in [true, false] {
                    let twice = 2 * 2500 * grid * boundary + offset;
                    let lots = if !open {
                        0
                    } else if offset < 0 {
                        boundary - 1
                    } else {
                        boundary
                    };
                    p.ids.push(InstanceId(9000 + p.ids.len() as u64));
                    p.wealth.push(10_000_000);
                    p.a.push(Rational::new(2, 5).unwrap());
                    p.b.push(Rational::new(3, 10).unwrap());
                    p.returns.push(Rational::new(twice, 2_400_000).unwrap());
                    p.price.push(2500);
                    p.lot_size.push(grid);
                    p.open.push(open);
                    expected.push(Expected {
                        case: "half-ore neighbourhood",
                        adjustment: Rational::new(twice, 2).unwrap(),
                        lots,
                        shares: lots * grid,
                    });
                }
            }
        }
    }
    check_partitions(&p, &expected);
}

fn check_cost_premises(plan: &ExecutionPlan, error: EvalError) {
    let EvalError::Arithmetic { expression, .. } = error else {
        panic!("expected cost failure")
    };
    let cost = plan
        .steps()
        .iter()
        .find(|step| step.source == expression)
        .unwrap();
    let PlanOperation::Binary {
        op: BinaryOperator::Multiply,
        left: PlanOperand::Input(price),
        right: PlanOperand::Input(size),
    } = cost.operation
    else {
        panic!("expected price times lot size")
    };
    for (slot, id) in [(price, fund::PRICE), (size, fund::LOT_SIZE)] {
        let input = plan.inputs()[slot.index()];
        assert_eq!(input.id, id);
        assert_eq!(
            input.assumption,
            Some(AssumptionRef {
                id: AssumptionId(id.0),
                revision: 1
            })
        );
    }
}

#[test]
fn first_selected_failure_preserves_instance_root_and_authored_premises() {
    let plan = fund_plan();
    let (mut p, expected) = fixture(1027);
    let overflow = 1024;
    let invalid = 1025;
    let closed = 1026;
    for row in [overflow, closed] {
        p.price[row] = i64::MAX;
        p.lot_size[row] = 2;
    }
    p.open[overflow] = true;
    p.open[closed] = false;
    p.lot_size[invalid] = 0;
    p.open[invalid] = false;
    let columns = p.columns(&plan);
    let arithmetic = EvalError::Arithmetic {
        instance: p.ids[overflow],
        root: fund::OUTPUTS[1],
        expression: fund::COST,
        reason: ArithmeticError::Overflow,
    };
    let domain = EvalError::InvalidInput {
        instance: p.ids[invalid],
        input: fund::LOT_SIZE,
        reason: InputDomainError::InvalidLotSize,
    };
    for width in widths() {
        for backend in backends() {
            let program = backend.prepare(&plan, target(width)).unwrap();
            let mut worker = program.create_worker();
            let mut out = Results::new(width);
            let good = BatchInputs {
                instances: &p.ids,
                columns: &columns,
                selection: Selection::Dense {
                    start: 0,
                    count: width,
                },
            };
            out.evaluate(&mut *worker, good).unwrap();
            out.check(&expected, good.selection);
            let saved = out.clone();
            for (row, error) in [(overflow, arithmetic), (invalid, domain)] {
                let mut selected = vec![closed; width];
                selected[width - 1] = row;
                for lane in [width - 1, width / 2, 0] {
                    selected[lane] = row;
                    if lane + 1 < width {
                        selected[lane + 1] = if row == overflow { invalid } else { overflow };
                    }
                    let actual = out
                        .evaluate(
                            &mut *worker,
                            BatchInputs {
                                selection: Selection::Sparse(&selected),
                                ..good
                            },
                        )
                        .unwrap_err();
                    assert_eq!(actual, error, "width {width}, lane {lane}");
                    if actual == arithmetic {
                        check_cost_premises(&plan, actual);
                    }
                    assert_eq!(out, saved);
                }
            }
            // A closed venue must skip the same overflowing cost.
            out.evaluate(
                &mut *worker,
                BatchInputs {
                    selection: Selection::Sparse(&[closed]),
                    ..good
                },
            )
            .unwrap();
            assert_eq!(out.adjustment[0], expected[closed].adjustment);
            assert_eq!((out.lots[0], out.shares[0]), (0, 0));
            out.evaluate(&mut *worker, good).unwrap();
            assert_eq!(out, saved);
        }
    }
}
