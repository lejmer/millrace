use super::cases::{Expected, fixture};
use super::{VM, backends, fund, fund_plan, target};
use millrace::{
    ActivationError, ArithmeticError, Column, ColumnData, ColumnId, CommittedBatch, Destination,
    EvalError, InstanceId, PopulationError, PreparedModel, RootId, RunError, Selection,
};

pub(super) fn check(
    batch: &CommittedBatch,
    sequence: u64,
    ids: &[InstanceId],
    expected: &[Expected],
    selection: Selection<'_>,
) {
    assert_eq!(batch.sequence(), sequence);
    let [
        Some(Column::Rational(adjustment)),
        Some(Column::Integer(lots)),
        Some(Column::Integer(shares)),
    ] = fund::OUTPUTS.map(|root| batch.column(root))
    else {
        panic!("missing fund results")
    };
    let n = selection.lane_count();
    assert_eq!(
        [
            batch.instances().len(),
            adjustment.len(),
            lots.len(),
            shares.len()
        ],
        [n; 4]
    );
    for lane in 0..n {
        let row = selection.row(lane).unwrap();
        let e = &expected[row];
        assert_eq!(
            (
                batch.instances()[lane],
                adjustment[lane],
                lots[lane],
                shares[lane]
            ),
            (ids[row], e.adjustment, e.lots, e.shares),
            "{}",
            e.case
        );
    }
    assert!(batch.column(RootId(999)).is_none());
}

#[test]
fn failure_in_final_block_never_publishes_a_prefix() {
    let plan = fund_plan();
    for backend in backends() {
        let model = PreparedModel::prepare(&plan, backend, target(4)).unwrap();
        let (p, expected) = fixture(13);
        let ids = p.ids.clone();
        let mut run = p.start(&model, 13);
        let all = Selection::Dense {
            start: 0,
            count: 13,
        };
        let previous = Selection::Sparse(&[9, 4, 0, 2, 5, 8]);
        let failed = ActivationError::Evaluation(EvalError::Arithmetic {
            instance: ids[12],
            root: fund::OUTPUTS[1],
            expression: fund::COST,
            reason: ArithmeticError::Overflow,
        });
        let price = ColumnId(fund::PRICE.0);
        let Some(Destination::Integer(values)) = run.input_mut(price) else {
            panic!()
        };
        values[12] = i64::MAX;
        assert_eq!(run.activate(all).err(), Some(failed));
        assert!(run.latest().is_none());

        // The rejected row isn't selected. A sparse activation can commit.
        check(
            run.activate(previous).unwrap(),
            1,
            &ids,
            &expected,
            previous,
        );
        assert_eq!(run.activate(all).err(), Some(failed));
        check(run.latest().unwrap(), 1, &ids, &expected, previous);
        let sparse = Selection::Sparse(&[1, 2, 3, 4, 5, 6, 7, 8, 12]);
        assert_eq!(run.activate(sparse).err(), Some(failed));
        check(run.latest().unwrap(), 1, &ids, &expected, previous);

        let Some(Destination::Integer(values)) = run.input_mut(price) else {
            panic!()
        };
        values[12] = 2000;
        check(run.activate(all).unwrap(), 2, &ids, &expected, all);
        run.reset_worker();
        check(run.latest().unwrap(), 2, &ids, &expected, all);
        check(run.activate(all).unwrap(), 3, &ids, &expected, all);
    }
}

#[test]
fn independent_runs_share_only_the_preparation() {
    let plan = fund_plan();
    for backend in backends() {
        let model = PreparedModel::prepare(&plan, backend, target(2)).unwrap();
        let (p, expected) = fixture(13);
        let mut a = p.clone().start(&model, 3);
        let mut b = p.clone().start(&model, 1);
        let selection = Selection::Sparse(&[6]);
        check(
            a.activate(selection).unwrap(),
            1,
            &p.ids,
            &expected,
            selection,
        );
        assert!(b.latest().is_none());
        let Some(Destination::Boolean(open)) = a.input_mut(ColumnId(fund::OPEN.0)) else {
            panic!()
        };
        open[6] = false;
        let batch = a.activate(selection).unwrap();
        assert_eq!(batch.sequence(), 2);
        assert!(matches!(
            batch.column(fund::OUTPUTS[1]),
            Some(Column::Integer([0]))
        ));
        check(
            b.activate(selection).unwrap(),
            1,
            &p.ids,
            &expected,
            selection,
        );
        assert!(matches!(
            a.latest().unwrap().column(fund::OUTPUTS[1]),
            Some(Column::Integer([0]))
        ));
        let empty = a.activate(Selection::Sparse(&[])).unwrap();
        assert_eq!(empty.sequence(), 3);
        assert!(empty.instances().is_empty());
        check(b.latest().unwrap(), 1, &p.ids, &expected, selection);
    }
}

#[test]
fn row_errors_are_relative_to_the_full_selection_and_capacity_is_hard() {
    let plan = fund_plan();
    let model = PreparedModel::prepare(&plan, &VM, target(2)).unwrap();
    let (p, expected) = fixture(10);
    let mut run = p.clone().start(&model, 5);
    let good = Selection::Sparse(&[2, 1, 1]);
    run.activate(good).unwrap();
    for invalid in [
        Selection::Sparse(&[0, 2, 1, 9, 10]),
        Selection::Dense { start: 6, count: 5 },
    ] {
        assert_eq!(
            run.activate(invalid).err(),
            Some(ActivationError::Evaluation(EvalError::InvalidRow {
                lane: 4
            }))
        );
    }
    assert_eq!(
        run.activate(Selection::Dense { start: 0, count: 6 }).err(),
        Some(ActivationError::TooManyLanes {
            requested: 6,
            capacity: 5
        })
    );
    check(run.latest().unwrap(), 1, &p.ids, &expected, good);
}

#[test]
fn population_binding_checks_identity_shape_and_capacity() {
    let plan = fund_plan();
    let model = PreparedModel::prepare(&plan, &VM, target(2)).unwrap();
    let id = InstanceId(8);
    let col = ColumnId(1);
    let money = || ColumnData::Integer(Box::new([10]));
    let population = |error| Some(RunError::Population(error));
    assert_eq!(
        model.start(vec![id, id], [], 1).err(),
        population(PopulationError::DuplicateInstance(id))
    );
    assert_eq!(
        model
            .start(vec![id], [(col, money()), (col, money())], 1)
            .err(),
        population(PopulationError::DuplicateColumn(col))
    );
    assert_eq!(
        model.start(vec![id], [], 1).err(),
        population(PopulationError::MissingColumn(col))
    );
    assert_eq!(
        model
            .start(vec![id], [(col, ColumnData::Boolean(Box::new([true])))], 1)
            .err(),
        population(PopulationError::WrongType(col))
    );
    assert_eq!(
        model.start(vec![], [(col, money())], 1).err(),
        population(PopulationError::WrongLength {
            column: col,
            expected: 0,
            actual: 1
        })
    );
}

#[test]
fn shared_input_slots_and_boolean_roots_survive_reordering() {
    use millrace::{
        BinaryOperator, ExpressionId, ExpressionIr, InputBinding, InputId, InputIr, ModelBuilder,
        OperandIr, QuantityType, Unit, compile_outputs,
    };
    let mut model = ModelBuilder::new();
    let x = InputId(1);
    let alias = InputId(2);
    let col = ColumnId(88);
    let ty = QuantityType::integer(Unit::Scalar);
    for id in [x, alias] {
        model
            .declare_input(id, InputIr::Direct(InputBinding::column(col, ty)))
            .unwrap();
    }
    model
        .define_expression(ExpressionId(1), ExpressionIr::Zero(ty))
        .unwrap();
    model
        .define_expression(
            ExpressionId(2),
            ExpressionIr::binary(
                BinaryOperator::Add,
                OperandIr::Input(x),
                OperandIr::Input(alias),
            ),
        )
        .unwrap();
    model
        .define_expression(
            ExpressionId(3),
            ExpressionIr::binary(
                BinaryOperator::Greater,
                OperandIr::Expression(ExpressionId(2)),
                OperandIr::Expression(ExpressionId(1)),
            ),
        )
        .unwrap();
    let roots = [RootId(9), RootId(7)];
    for (root, step) in roots.into_iter().zip([3, 2]) {
        model.declare_output(root, ExpressionId(step)).unwrap();
    }
    let plan = compile_outputs(model.as_ir(), &roots).unwrap();
    let ids = vec![InstanceId(91), InstanceId(4), InstanceId(61)];
    for backend in backends() {
        let prepared = PreparedModel::prepare(&plan, backend, target(2)).unwrap();
        let start = |capacity| {
            prepared.start(
                ids.clone(),
                [(col, ColumnData::Integer(Box::new([2, 0, -1])))],
                capacity,
            )
        };
        assert!(matches!(start(usize::MAX), Err(RunError::Capacity { .. })));
        let mut run = start(4).unwrap();
        let batch = run.activate(Selection::Sparse(&[2, 0, 1, 0])).unwrap();
        assert_eq!(batch.instances(), [ids[2], ids[0], ids[1], ids[0]]);
        assert!(matches!(
            batch.column(roots[0]),
            Some(Column::Boolean([false, true, false, true]))
        ));
        assert!(matches!(
            batch.column(roots[1]),
            Some(Column::Integer([-2, 4, 0, 4]))
        ));
        let decision = millrace::project_results(&run, 1)
            .unwrap()
            .explain(1)
            .unwrap();
        assert_eq!(
            decision.outputs[0].value,
            millrace::ScalarValue::Boolean(true)
        );
        assert_eq!(decision.outputs[1].value, millrace::ScalarValue::Integer(4));
        assert_eq!(decision.inputs.len(), 2);
        assert!(
            decision
                .inputs
                .iter()
                .all(|i| i.assumption.is_none() && i.column == Some(col))
        );
    }
}

#[test]
#[ignore = "release measurement, run explicitly"]
fn measure_activation() {
    use std::hint::black_box;
    use std::time::{Duration, Instant};
    let plan = fund_plan();
    for (name, backend) in ["scalar", "vm"].into_iter().zip(backends()) {
        let incoming = Instant::now();
        let model = PreparedModel::prepare(&plan, backend, target(256)).unwrap();
        println!("{name} preparation {:?}", incoming.elapsed());
        for size in [1026, 65_536] {
            let (mut p, expected) = fixture(size);
            let bad = size - 1;
            p.price[bad] = i64::MAX;
            p.lot_size[bad] = 2;
            p.open[bad] = true;
            let ids = p.ids.clone();
            let fault = ActivationError::Evaluation(EvalError::Arithmetic {
                instance: ids[bad],
                root: fund::OUTPUTS[1],
                expression: fund::COST,
                reason: ArithmeticError::Overflow,
            });
            let now = Instant::now();
            let mut run = p.start(&model, 1025);
            let init = now.elapsed();
            let rows: Vec<_> = (0..17).map(|i| i * 61).collect();
            let mut rejected: Vec<_> = (0..1025).collect();
            rejected[1024] = bad;
            let mut seq = 0;
            for (pattern, selection, calls) in [
                (
                    "dense",
                    Selection::Dense {
                        start: 0,
                        count: 1025,
                    },
                    4,
                ),
                ("sparse", Selection::Sparse(&rows), 128),
                ("failed", Selection::Sparse(&rejected), 4),
            ] {
                let mut sweep = || {
                    let mut elapsed = Duration::ZERO;
                    for _ in 0..calls {
                        let start = Instant::now();
                        let result = run.activate(black_box(selection));
                        elapsed += start.elapsed();
                        if pattern == "failed" {
                            assert_eq!(result.err(), Some(fault));
                            assert_eq!(run.latest().unwrap().sequence(), seq);
                        } else {
                            seq += 1;
                            check(result.unwrap(), seq, &ids, &expected, selection);
                        }
                    }
                    elapsed.as_secs_f64() * 1e6 / f64::from(calls)
                };
                sweep();
                let mut times = [0.; 7];
                for sample in &mut times {
                    *sample = sweep();
                }
                times.sort_by(f64::total_cmp);
                println!("{name} {size} {pattern} start {init:?} us/call {times:.2?}");
            }
        }
    }
}

#[test]
fn checkpoint_replays_ordered_evidence_then_restores_edited_working_inputs() {
    use millrace::{
        Checkpoint, CheckpointError, Currency, EventType, InboxId, InboxIr, InboxPolicy, LedgerIr,
        ModelBuilder, NumericalBinding, OpeningBalances, RESULT_VERSION, ReplayContext,
        ReplayRevision, ScalarValue, compile_settlement, project_results,
    };
    let mut m = ModelBuilder::new();
    m.declare_inbox(
        InboxId(1),
        InboxIr {
            recipient: InstanceId(1),
            sources: [InstanceId(2)].into(),
            payload: EventType::Claim,
            policy: InboxPolicy::Collect,
        },
    )
    .unwrap();
    m.declare_ledger(LedgerIr::new(Currency::SEK, InboxId(1)))
        .unwrap();
    let settlement = compile_settlement(m.as_ir()).unwrap();
    let opening = OpeningBalances::bind(&settlement, Currency::SEK, []).unwrap();
    let plan = fund_plan();
    let (p, expected) = fixture(13);
    let columns: Vec<_> = p
        .columns(&plan)
        .iter()
        .map(|col| {
            (
                col.id,
                match col.values {
                    Column::Integer(v) => ColumnData::Integer(v.into()),
                    Column::Boolean(v) => ColumnData::Boolean(v.into()),
                    Column::Rational(v) => ColumnData::Rational(v.into()),
                },
            )
        })
        .collect();
    let rev = ReplayRevision {
        model: 10,
        calendar: 1,
        data: 1,
    };
    let sparse = Selection::Sparse(&[9, 4, 0, 9, 12]);
    let (snapshot, decision) = {
        let prepared = PreparedModel::prepare(&plan, &VM, target(2)).unwrap();
        let ctx = ReplayContext::new(
            rev,
            &opening,
            Some(NumericalBinding {
                model: &prepared,
                instances: &p.ids,
                columns: &columns,
                capacity: 13,
            }),
        )
        .unwrap();
        let mut run = ctx.start(99, 2048).unwrap();
        check(run.activate(sparse).unwrap(), 1, &p.ids, &expected, sparse);
        let decision = project_results(run.simulation().unwrap(), RESULT_VERSION)
            .unwrap()
            .explain(4)
            .unwrap();
        run.edit(ColumnId(7), 12, ScalarValue::Boolean(true))
            .unwrap();
        run.edit(ColumnId(5), 12, ScalarValue::Integer(i64::MAX))
            .unwrap();
        run.edit(ColumnId(6), 12, ScalarValue::Integer(2)).unwrap();
        run.edit(
            ColumnId(4),
            9,
            ScalarValue::Ratio {
                numerator: 3,
                denominator: 8,
            },
        )
        .unwrap();
        let all = Selection::Dense {
            start: 0,
            count: 13,
        };
        assert!(matches!(
            run.activate(all),
            Err(CheckpointError::Activation(ActivationError::Evaluation(
                EvalError::Arithmetic {
                    reason: ArithmeticError::Overflow,
                    ..
                }
            )))
        ));
        (run.checkpoint(), decision)
    };
    for backend in backends() {
        let prepared = PreparedModel::prepare(&plan, backend, target(7)).unwrap();
        let binding = NumericalBinding {
            model: &prepared,
            instances: &p.ids,
            columns: &columns,
            capacity: 13,
        };
        let ctx = ReplayContext::new(rev, &opening, Some(binding)).unwrap();
        let smaller = ReplayContext::new(
            rev,
            &opening,
            Some(NumericalBinding {
                capacity: 12,
                ..binding
            }),
        )
        .unwrap();
        assert!(smaller.restore(&snapshot, 0).is_err());
        let mut run = ctx
            .restore(&Checkpoint::from_bytes(snapshot.as_bytes()).unwrap(), 2048)
            .unwrap();
        let sim = run.simulation().unwrap();
        check(sim.latest().unwrap(), 1, &p.ids, &expected, sparse);
        assert_eq!(
            project_results(sim, RESULT_VERSION)
                .unwrap()
                .explain(4)
                .unwrap(),
            decision
        );
        assert!(
            matches!(sim.population().column(ColumnId(4)),Some(Column::Rational(v)) if v[9].numerator()==3 && v[9].denominator()==8)
        );
        assert!(
            matches!(run.activate(Selection::Dense{start:0,count:13}),Err(CheckpointError::Activation(ActivationError::Evaluation(EvalError::Arithmetic{instance,reason:ArithmeticError::Overflow,..}))) if instance==p.ids[12])
        );
        assert_eq!(run.checkpoint().as_bytes(), snapshot.as_bytes());
        run.activate(Selection::Sparse(&[])).unwrap();
        let empty = ctx.restore(&run.checkpoint(), 0).unwrap();
        assert_eq!(empty.settlement().sequence(), 0);
        let batch = empty.simulation().unwrap().latest().unwrap();
        assert_eq!(batch.sequence(), 2);
        assert!(batch.instances().is_empty());
    }
}
