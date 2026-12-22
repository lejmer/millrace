use millrace::{
    BinaryOperator, ColumnId, ExecutionPlan, ExpressionId, ExpressionIr, InputId, InstanceId,
    ModelBuilder, OperandIr, QuantityType, RootId, Unit, compile_outputs,
};
use millrace_backend::{
    Backend, BatchInputs, Column, Destination, EvalError, InputColumn, OutputColumn, PrepareError,
    Selection,
};
use millrace_numerics::{ArithmeticError, Rational};
use millrace_vm::BytecodeBackend;

use super::{VM, backends, fund_plan, target};

fn input(id: u64) -> OperandIr {
    OperandIr::Input(InputId(id))
}

fn result(id: u64) -> OperandIr {
    OperandIr::Expression(ExpressionId(id))
}

fn branch(guard: u64, yes: u64, no: u64) -> ExpressionIr {
    ExpressionIr::If {
        guard: result(guard),
        when_true: result(yes),
        when_false: result(no),
    }
}

fn compile(expressions: &[ExpressionIr], roots: &[u64]) -> ExecutionPlan {
    let mut model = ModelBuilder::new();
    for id in [InputId(1), InputId(2)] {
        model
            .bind_quantity_column(id, QuantityType::integer(Unit::Scalar))
            .unwrap();
    }
    for (i, &expression) in expressions.iter().enumerate() {
        model
            .define_expression(ExpressionId(i as u64 + 1), expression)
            .unwrap();
    }
    let mut outputs = Vec::new();
    for &id in roots {
        let root = RootId(100 + id);
        model.declare_output(root, ExpressionId(id)).unwrap();
        outputs.push(root);
    }
    compile_outputs(model.as_ir(), &outputs).unwrap()
}

fn columns<'a>(x: &'a [i64], y: &'a [i64]) -> [InputColumn<'a>; 2] {
    [
        InputColumn {
            id: ColumnId(1),
            values: Column::Integer(x),
        },
        InputColumn {
            id: ColumnId(2),
            values: Column::Integer(y),
        },
    ]
}

#[test]
fn nested_masks_preserve_boolean_and_ratio_results_across_word_boundaries() {
    // x > 0 ? (y > 0 ? x/y : 1) : 0. No lane with y == 0 may divide.
    let plan = compile(
        &[
            ExpressionIr::Zero(QuantityType::integer(Unit::Scalar)),
            ExpressionIr::binary(BinaryOperator::Greater, input(1), result(1)),
            ExpressionIr::binary(BinaryOperator::Greater, input(2), result(1)),
            ExpressionIr::binary(BinaryOperator::Divide, input(1), input(2)),
            ExpressionIr::One,
            ExpressionIr::Zero(QuantityType::rational(Unit::Scalar)),
            branch(3, 4, 5),
            branch(2, 7, 6),
            branch(2, 3, 2),
            ExpressionIr::binary(BinaryOperator::Greater, result(8), result(5)),
        ],
        &[8, 9, 10],
    );
    let ids: Vec<_> = (0..140).map(InstanceId).collect();
    let x: Vec<_> = (0..140)
        .map(|i| if i % 3 == 0 { 0 } else { i + 1 })
        .collect();
    let y: Vec<_> = (0..140).map(|i| if i % 5 == 1 { 0 } else { 3 }).collect();
    let views = columns(&x, &y);
    let rows: Vec<_> = (0..130).map(|i| (i * 37) % 140).collect();
    for backend in backends() {
        let prepared = backend.prepare(&plan, target(130)).unwrap();
        let mut worker = prepared.create_worker();
        for selection in [
            Selection::Dense {
                start: 1,
                count: 130,
            },
            Selection::Sparse(&rows),
            Selection::Dense {
                start: 2,
                count: 65,
            },
            Selection::Sparse(&[0, 0, 3, 6, 9]),
            Selection::Dense {
                start: 0,
                count: 64,
            },
            Selection::Dense {
                start: usize::MAX,
                count: 0,
            },
            Selection::Sparse(&rows[..127]),
        ] {
            let mut values = [Rational::from(-1); 131];
            let mut taken = [true; 131];
            let mut large = [false; 131];
            worker
                .evaluate(
                    BatchInputs {
                        instances: &ids,
                        columns: &views,
                        selection,
                    },
                    &mut [
                        OutputColumn {
                            root: RootId(108),
                            values: Destination::Rational(&mut values),
                        },
                        OutputColumn {
                            root: RootId(109),
                            values: Destination::Boolean(&mut taken),
                        },
                        OutputColumn {
                            root: RootId(110),
                            values: Destination::Boolean(&mut large),
                        },
                    ],
                )
                .unwrap();
            let n = selection.lane_count();
            for lane in 0..n {
                let row = selection.row(lane).unwrap();
                let expected = if x[row] == 0 {
                    0.into()
                } else if y[row] == 0 {
                    1.into()
                } else {
                    Rational::new(x[row], y[row]).unwrap()
                };
                assert_eq!(values[lane], expected);
                assert_eq!(taken[lane], x[row] > 0 && y[row] > 0);
                assert_eq!(large[lane], expected > 1.into());
            }
            assert!(values[n..].iter().all(|&x| x == (-1).into()));
            assert!(taken[n..].iter().all(|&x| x));
            assert!(large[n..].iter().all(|&x| !x));
        }
    }
}

#[test]
fn first_failed_lane_wins_across_arms_roots_and_invalid_rows() {
    // Root 103 stages a value before any possible fault. In the next
    // root the true arm divides by y and the false arm divides by x.
    let plan = compile(
        &[
            ExpressionIr::Zero(QuantityType::integer(Unit::Scalar)),
            ExpressionIr::binary(BinaryOperator::Greater, input(1), result(1)),
            ExpressionIr::One,
            ExpressionIr::binary(BinaryOperator::Divide, result(3), input(2)),
            ExpressionIr::binary(BinaryOperator::Divide, result(3), input(1)),
            branch(2, 4, 5),
            ExpressionIr::binary(BinaryOperator::Add, input(1), input(1)),
        ],
        &[3, 6, 7],
    );
    let views = columns(&[0, 1, i64::MAX, 1], &[1, 0, 1, 1]);
    let ids = [
        InstanceId(42),
        InstanceId(22),
        InstanceId(81),
        InstanceId(17),
    ];
    for backend in backends() {
        let prepared = backend.prepare(&plan, target(130)).unwrap();
        let mut worker = prepared.create_worker();
        let mut rows = vec![3; 66];
        rows.extend([0, 1, 999]);
        for (indices, instance, root, expr, reason) in [
            (&rows[..], 42, 106, 5, ArithmeticError::DivisionByZero),
            (&[2, 0, 1, 999][..], 81, 107, 7, ArithmeticError::Overflow),
            (&[1, 2, 0][..], 22, 106, 4, ArithmeticError::DivisionByZero),
        ] {
            let mut a = [Rational::from(47); 130];
            let mut b = a;
            let mut c = [47; 130];
            let error = worker.evaluate(
                BatchInputs {
                    instances: &ids,
                    columns: &views,
                    selection: Selection::Sparse(indices),
                },
                &mut [
                    OutputColumn {
                        root: RootId(103),
                        values: Destination::Rational(&mut a),
                    },
                    OutputColumn {
                        root: RootId(106),
                        values: Destination::Rational(&mut b),
                    },
                    OutputColumn {
                        root: RootId(107),
                        values: Destination::Integer(&mut c),
                    },
                ],
            );
            assert_eq!(
                error,
                Err(EvalError::Arithmetic {
                    instance: InstanceId(instance),
                    root: RootId(root),
                    expression: ExpressionId(expr),
                    reason
                })
            );
            assert_eq!(a, [47.into(); 130]);
            assert_eq!(a, b);
            assert_eq!(c, [47; 130]);
        }
    }
}

#[test]
fn empty_arm_skips_a_faulting_scalar_and_reused_worker_masks_stale_tail_bits() {
    let plan = compile(
        &[
            ExpressionIr::Zero(QuantityType::integer(Unit::Scalar)),
            ExpressionIr::binary(BinaryOperator::Greater, input(1), result(1)),
            ExpressionIr::One,
            ExpressionIr::binary(BinaryOperator::Divide, result(3), result(1)),
            branch(2, 4, 3),
        ],
        &[5],
    );
    let ids = [InstanceId(11); 66];
    let mut x = [0; 66];
    x[65] = 1;
    let views = [InputColumn {
        id: ColumnId(1),
        values: Column::Integer(&x),
    }];
    let prepared = VM.prepare(&plan, target(66)).unwrap();
    let mut worker = prepared.create_worker();
    let mut values = [Rational::from(7); 66];
    for count in [66, 65, 1, 64] {
        let result = worker.evaluate(
            BatchInputs {
                instances: &ids,
                columns: &views,
                selection: Selection::Dense { start: 0, count },
            },
            &mut [OutputColumn {
                root: RootId(105),
                values: Destination::Rational(&mut values),
            }],
        );
        if count == 66 {
            assert!(matches!(
                result,
                Err(EvalError::Arithmetic {
                    expression: ExpressionId(4),
                    reason: ArithmeticError::DivisionByZero,
                    ..
                })
            ));
            assert_eq!(values, [7.into(); 66]);
        } else {
            result.unwrap();
            assert!(values[..count].iter().all(|&v| v == 1.into()));
            assert_eq!(values[65], 7.into());
        }
    }
}

#[test]
fn scalar_guard_selects_a_vector_and_broadcasts_a_boolean_output() {
    // The true arm would overflow for the final row.
    let plan = compile(
        &[
            ExpressionIr::One,
            ExpressionIr::binary(BinaryOperator::Greater, result(1), result(1)),
            ExpressionIr::binary(BinaryOperator::Add, input(1), input(1)),
            ExpressionIr::Floor(input(1)),
            ExpressionIr::binary(BinaryOperator::Subtract, result(4), input(2)),
            ExpressionIr::Zero(QuantityType::integer(Unit::Scalar)),
            ExpressionIr::binary(BinaryOperator::Max, result(6), result(5)),
            branch(2, 3, 7),
        ],
        &[8, 2],
    );
    let views = columns(&[-1, 21, i64::MAX], &[2, 8, 1]);
    for backend in backends() {
        let prepared = backend.prepare(&plan, target(3)).unwrap();
        let mut results = [-1; 3];
        let mut flags = [true; 3];
        prepared
            .create_worker()
            .evaluate(
                BatchInputs {
                    instances: &[InstanceId(11), InstanceId(12), InstanceId(13)],
                    columns: &views,
                    selection: Selection::Dense { start: 0, count: 3 },
                },
                &mut [
                    OutputColumn {
                        root: RootId(108),
                        values: Destination::Integer(&mut results),
                    },
                    OutputColumn {
                        root: RootId(102),
                        values: Destination::Boolean(&mut flags),
                    },
                ],
            )
            .unwrap();
        assert_eq!(results, [0, 13, i64::MAX - 1]);
        assert_eq!(flags, [false; 3]);
    }
}

#[test]
fn preparation_enforces_budget_and_counts_all_worker_buffers() {
    let plan = fund_plan();
    let backend = BytecodeBackend {
        instruction_limit: 25,
    };
    assert!(matches!(
        backend.prepare(&plan, target(1)),
        Err(PrepareError::InstructionLimit { limit: 25, .. })
    ));
    for lanes in [1, 63, 64, 65, 256] {
        let prepared = VM.prepare(&plan, target(lanes)).unwrap();
        // 24 scalar bytes, 80 vector bytes per lane, five rational
        // inputs, one integer input, three outputs and three packed masks.
        assert_eq!(
            prepared.scratch_layout().bytes,
            24 + (80 + 5 * 16 + 8 + 32) * lanes + 3 * 8 * lanes.div_ceil(64)
        );
    }
}
