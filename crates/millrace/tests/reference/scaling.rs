use super::kernels as linked;
use super::{
    ScalarBackend, VM,
    cases::{fixture, fund_plan, target},
    fund, mandate,
    runtime::check,
};
use millrace::{
    Backend, BinaryOperator as Bin, ExecutionPlan, ExpressionId, PlanOperand as Arg, PlanOperation as Op, PlanOutput,
    PlanStep, PlanStepId as Id, PreparedModel, QuantityType, RootId, Selection, Unit,
    optimization::passes::{Cache, Through, optimize},
    parallel::{Compute, Order},
};

const LEVELS: [Through; 4] = [
    Through::Fold,
    Through::Specialize,
    Through::Fuse,
    Through::Share,
];

#[test]
fn same_decisions_at_every_pass_and_partition() {
    let original = fund_plan();

    let (p, expected) = fixture(2057);

    let rows = (0..2057).rev().chain([0, 5, 5]).collect::<Vec<_>>();

    for level in LEVELS {
        let r = optimize(&original, level, 512).unwrap();

        for workers in [1, 2, 5] {
            let pool = Compute::new(workers.try_into().unwrap()).unwrap();
            let mut backends: Vec<&dyn Backend> = vec![&ScalarBackend, &VM];

            if r.plan() == &original {
                backends.push(&linked::fund::BACKEND)
            }

            if level >= Through::Fuse {
                backends.push(&linked::optimized::BACKEND)
            }

            for backend in backends {
                for width in [1, 63, 256] {
                    let model = PreparedModel::prepare(r.plan(), backend, target(width)).unwrap();
                    let mut run = p.clone().start(&model, rows.len());
                    let mut group = run.parallel(&pool, 1 << 24);

                    for (i, selection) in [
                        Selection::Sparse(&[]),
                        Selection::Dense { start: 0, count: 2057 },
                        Selection::Sparse(&rows),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let batch = group
                            .activate(
                                selection,
                                if i == 1 {
                                    Order::Forward
                                } else {
                                    Order::Reverse
                                },
                            )
                            .unwrap();

                        check(batch, i as u64 + 1, &p.ids, &expected, selection);
                    }
                }
            }
        }
    }
}

#[test]
fn partitions_never_override_earlier_fault_or_commit_prefix() {
    let plan = fund_plan();
    let pool = Compute::new(4.try_into().unwrap()).unwrap();

    let (mut p, expected) = fixture(1027);

    p.price[500] = i64::MAX;
    p.lot_size[500] = 2;
    p.open[500] = true;
    p.price[0] = i64::MAX;
    p.lot_size[0] = 2;
    p.open[0] = false;
    p.lot_size[999] = 0;

    for level in LEVELS {
        let r = optimize(&plan, level, 512).unwrap();

        let native = if r.plan() == &plan {
            &linked::fund::BACKEND
        } else {
            &linked::optimized::BACKEND
        };

        let reference = PreparedModel::prepare(&plan, &ScalarBackend, target(37)).unwrap();
        let mut serial = p.clone().start(&reference, 1027);

        for b in [&VM as &dyn Backend, native] {
            let m = PreparedModel::prepare(r.plan(), b, target(37)).unwrap();
            let mut run = p.clone().start(&m, 1027);
            let mut group = run.partitioned(&pool, 1 << 24, 11);
            let good = Selection::Dense { start: 1, count: 60 };

            group.activate(good, Order::Reverse).unwrap();

            let mut rows = vec![0; 1027];

            for faults in [[500, 999, 1027], [999, 1027, 500], [1027, 500, 999]] {
                rows[77] = faults[0];
                rows[512] = faults[1];
                rows[981] = faults[2];

                let s = Selection::Sparse(&rows);
                let error = serial.activate(s).err().unwrap();

                for order in [Order::Forward, Order::Reverse] {
                    assert_eq!(group.activate(s, order).err(), Some(error));
                    check(group.latest().unwrap(), 1, &p.ids, &expected, good);
                }
            }
        }
    }
}

#[test]
fn linked_layout_and_mandate_are_checked_before_publication() {
    let mut model = fund::build_model().unwrap();

    mandate::attach(&mut model, false).unwrap();

    let plan = millrace::compile_outputs(model.as_ir(), &fund::OUTPUTS).unwrap();

    assert!(matches!(
        linked::fund::BACKEND.prepare(&plan, target(2)),
        Err(millrace::PrepareError::InvalidProgram)
    ));

    assert!(linked::mandate::BACKEND.prepare(&plan, target(usize::MAX)).is_err());

    let (mut p, _) = fixture(10);

    p.b[4] = 1.into();

    let evaluate = |b: &dyn Backend| {
        let m = PreparedModel::prepare(&plan, b, target(2)).unwrap();
        let mut run = p.clone().start(&m, 10);

        run.activate(Selection::Sparse(&[3, 1, 4, 0])).err().unwrap()
    };

    assert_eq!(evaluate(&VM), evaluate(&linked::mandate::BACKEND));
}

#[test]
fn elimination_keeps_origins_and_failure_demand() {
    let ty = QuantityType::rational(Unit::Scalar).into();
    let step = |i, operation| PlanStep { source: ExpressionId(i), operation, ty };

    let op = |op, a, b| Op::Binary {
        op,
        left: Arg::Result(Id(a)),
        right: Arg::Result(Id(b)),
    };

    let steps = vec![
        step(1, Op::One),
        step(2, Op::One),
        step(3, op(Bin::Subtract, 0, 1)),
        step(4, op(Bin::Divide, 0, 2)),
        step(5, op(Bin::Subtract, 3, 3)),
    ];

    let outputs = [0, 1, 4]
        .into_iter()
        .enumerate()
        .map(|(i, id)| PlanOutput { root: RootId(i as u64), step: Id(id) })
        .collect();

    let plan = ExecutionPlan::from_parts(Box::new([]), steps.into(), outputs).unwrap();
    let mut cache = Cache::default();

    assert!(cache.get(&plan, Through::Share, 7).is_none());

    let r = cache.get(&plan, Through::Share, 8).unwrap();

    assert_eq!(r.destination(Id(1)), Some(Id(0)));
    assert_eq!(r.origins(Id(0)), [Id(0), Id(1)]);
    assert!(r.uniform(Id(0)));
    assert!(matches!(r.plan().steps()[1].operation, Op::Zero(_)));

    for level in LEVELS {
        let r = optimize(&plan, level, 8).unwrap();
        let model = PreparedModel::prepare(r.plan(), &VM, target(1)).unwrap();
        let mut run = model.start(vec![millrace::InstanceId(1)], [], 1).unwrap();

        assert!(matches!(
            run.activate(Selection::Sparse(&[0])).err(),
            Some(millrace::ActivationError::Evaluation(millrace::EvalError::Arithmetic {
                expression: ExpressionId(4),
                ..
            }))
        ));
    }

    let next = fund_plan();

    assert_eq!(cache.get(&next, Through::Share, 4096).unwrap().original(), &next);
}

#[test]
fn specializing_a_fixed_guard_never_evaluates_the_other_arm() {
    use millrace::{BindingSource, ScalarValue};

    let plan = fund_plan();
    let mut inputs = plan.inputs().to_vec();
    let open = inputs.iter().position(|i| i.id == fund::OPEN).unwrap();

    inputs[open].binding.source = BindingSource::Fixed(ScalarValue::Boolean(false));

    let closed = ExecutionPlan::from_parts(inputs.into(), plan.steps().into(), plan.outputs().into()).unwrap();
    let optimized = optimize(&closed, Through::Specialize, 512).unwrap();
    let mut cache = Cache::default();

    cache.get(&plan, Through::Specialize, 512).unwrap();
    assert_eq!(cache.get(&closed, Through::Specialize, 512).unwrap().plan(), optimized.plan());
    assert!(cache.reused_steps() < closed.steps().len());

    assert_eq!(
        cache.get(&plan, Through::Share, 512).unwrap().plan(),
        optimize(&plan, Through::Share, 512).unwrap().plan()
    );

    assert!(!optimized.plan().steps().iter().any(|s| s.source == fund::COST));

    let (mut p, mut expected) = fixture(13);

    p.price.fill(i64::MAX);
    p.lot_size.fill(2);

    for e in &mut expected {
        e.lots = 0;

        e.shares = 0
    }

    let selection = Selection::Dense { start: 0, count: 13 };

    for level in LEVELS {
        let r = optimize(&closed, level, 512).unwrap();
        let program = VM.prepare(r.plan(), target(13)).unwrap();
        let mut out = super::cases::Results::new(13);

        out.evaluate(
            &mut *program.create_worker(),
            millrace_backend::BatchInputs {
                instances: &p.ids,
                columns: &p.columns(r.plan()),
                selection,
            },
        )
        .unwrap();

        out.check(&expected, selection);
    }
}

#[test]
fn nested_studies_share_one_pool_and_reduce_in_input_order() {
    let pool = Compute::new(3.try_into().unwrap()).unwrap();
    let plan = fund_plan();
    let model = PreparedModel::prepare(&plan, &VM, target(31)).unwrap();

    let (p, expected) = fixture(2057);

    let mut jobs = (0..7).map(|_| p.clone().start(&model, 2057)).collect::<Vec<_>>();

    pool.evaluate(&mut jobs, |i, r| {
        let mut team = r.parallel(
            &pool,
            if i % 2 == 0 {
                0
            } else {
                1 << 20
            },
        );

        let selection = Selection::Dense { start: i, count: 2057 - i };

        check(
            team.activate(selection, Order::Reverse).unwrap(),
            1,
            &p.ids,
            &expected,
            selection,
        );
    });

    let total = jobs
        .iter()
        .flat_map(|r| match r.latest().unwrap().column(fund::OUTPUTS[2]) {
            Some(millrace::Column::Integer(shares)) => shares,
            _ => panic!(),
        })
        .try_fold(0i64, |sum, &v| sum.checked_add(v))
        .unwrap();

    assert_eq!(total, (0..7).flat_map(|i| &expected[i..]).map(|e| e.shares).sum::<i64>());
}

#[test]
fn fused_floor_preserves_ratio_output_and_earliest_divide_error() {
    use millrace::{
        Column, ColumnData, ColumnId, InputBinding, InputId, InstanceId, PlanInput, PlanInputSlot, Rational,
    };

    let ratio = QuantityType::rational(Unit::Scalar);

    let inputs = [PlanInput {
        id: InputId(1),
        binding: InputBinding::column(ColumnId(1), ratio),
        assumption: None,
    }];

    let steps = [
        PlanStep {
            source: ExpressionId(1),
            ty: ratio.into(),
            operation: Op::One,
        },
        PlanStep {
            source: ExpressionId(2),
            ty: ratio.into(),
            operation: Op::Binary {
                op: Bin::Divide,
                left: Arg::Result(Id(0)),
                right: Arg::Input(PlanInputSlot(0)),
            },
        },
        PlanStep {
            source: ExpressionId(3),
            ty: QuantityType::integer(Unit::Scalar).into(),
            operation: Op::Floor(Arg::Result(Id(1))),
        },
    ];

    let outputs = [
        PlanOutput { root: RootId(0), step: Id(2) },
        PlanOutput { root: RootId(1), step: Id(1) },
    ];

    let plan = ExecutionPlan::from_parts(Box::new(inputs), Box::new(steps), Box::new(outputs)).unwrap();

    for backend in [&VM as &dyn Backend, &ScalarBackend] {
        let model = PreparedModel::prepare(&plan, backend, target(4)).unwrap();

        let mut run = model
            .start(
                (0..4).map(InstanceId).collect(),
                [(ColumnId(1), ColumnData::Integer(Box::new([-2, 3, 0, 0])))],
                4,
            )
            .unwrap();

        let batch = run.activate(Selection::Sparse(&[0, 1])).unwrap();

        assert!(matches!(batch.column(RootId(0)), Some(Column::Integer([-1, 0]))));

        let Some(Column::Rational(r)) = batch.column(RootId(1)) else {
            panic!()
        };

        assert_eq!(r, [Rational::new(-1, 2).unwrap(), Rational::new(1, 3).unwrap()]);

        assert!(matches!(
            run.activate(Selection::Sparse(&[1, 3, 2])).err(),
            Some(millrace::ActivationError::Evaluation(millrace::EvalError::Arithmetic {
                instance: InstanceId(3),
                expression: ExpressionId(2),
                root: RootId(0),
                reason: millrace::ArithmeticError::DivisionByZero
            }))
        ));

        assert_eq!(run.latest().unwrap().sequence(), 1);
    }
}

#[test]
fn edits_invalidate_only_dependent_facts_and_rebuild_origins() {
    let make = |changed: bool| {
        let q = QuantityType::rational(Unit::Scalar);
        let step = |i, operation| PlanStep { source: ExpressionId(i), ty: q.into(), operation };

        let sub = |a, b| Op::Binary {
            op: Bin::Subtract,
            left: Arg::Result(Id(a)),
            right: Arg::Result(Id(b)),
        };

        ExecutionPlan::from_parts(
            Box::new([]),
            Box::new([
                step(
                    1,
                    if changed {
                        Op::Zero(q)
                    } else {
                        Op::One
                    },
                ),
                step(2, Op::One),
                step(3, sub(1, 0)),
                step(4, sub(1, 1)),
                step(5, sub(2, 3)),
            ]),
            Box::new([PlanOutput { root: RootId(0), step: Id(4) }]),
        )
        .unwrap()
    };

    let first = make(false);
    let next = make(true);
    let mut cache = Cache::default();

    for (plan, reused) in [(&first, 0), (&next, 2), (&next, 5), (&first, 2)] {
        let cold = optimize(plan, Through::Share, 6).unwrap();
        let hot = cache.get(plan, Through::Share, 6).unwrap();

        assert_eq!(cold.plan(), hot.plan());

        for i in 0..5 {
            assert_eq!(cold.destination(Id(i)), hot.destination(Id(i)));
        }

        for i in 0..hot.plan().steps().len() {
            assert_eq!(cold.origins(Id(i)), hot.origins(Id(i)));
            assert_eq!(cold.uniform(Id(i)), hot.uniform(Id(i)));
        }

        assert_eq!(cache.reused_steps(), reused);
        assert!(cache.get(plan, Through::Share, 5).is_none());
    }
}

#[test]
fn shared_reservations_release_and_fallback_without_blocking() {
    let plan = fund_plan();
    let model = PreparedModel::prepare(&plan, &VM, target(31)).unwrap();

    let (p, expected) = fixture(2057);

    let mut a = p.clone().start(&model, 2057);
    let mut b = p.clone().start(&model, 2057);
    let cpus = 2.try_into().unwrap();
    let probe = Compute::new(cpus).unwrap();
    let limit = a.partitioned(&probe, usize::MAX, 8).reserved_bytes();

    assert!(limit > 0);
    assert_eq!(probe.reserved_bytes(), 0);

    let pool = Compute::with_scratch_limit(cpus, limit).unwrap();
    let selection = Selection::Dense { start: 0, count: 2057 };

    {
        let mut first = a.partitioned(&pool, limit, 8);
        let mut second = b.parallel(&pool, limit);

        assert_eq!(first.partitions(), 8);
        assert_eq!(second.partitions(), 1);
        assert_eq!(second.reserved_bytes(), 0);
        assert_eq!(pool.reserved_bytes(), limit);

        for team in [&mut first, &mut second] {
            check(
                team.activate(selection, Order::Reverse).unwrap(),
                1,
                &p.ids,
                &expected,
                selection,
            );
        }
    }

    assert_eq!(pool.reserved_bytes(), 0);
    assert_eq!(b.partitioned(&pool, limit / 2, 8).partitions(), 4);

    let mut runs = (0..16).map(|_| p.clone().start(&model, 2057)).collect::<Vec<_>>();

    pool.evaluate(&mut runs, |_, run| {
        let mut team = run.partitioned(&pool, limit, 7);

        assert!(pool.reserved_bytes() <= limit);

        check(
            team.activate(selection, Order::Forward).unwrap(),
            1,
            &p.ids,
            &expected,
            selection,
        );
    });

    assert_eq!(pool.reserved_bytes(), 0);
}
