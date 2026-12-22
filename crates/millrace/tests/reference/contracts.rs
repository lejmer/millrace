use super::{backends, fund_plan, target};
use millrace::{
    BinaryOperator, ColumnId, ExecutionPlan, ExpressionId, ExpressionIr, InputId, InstanceId,
    ModelBuilder, OperandIr, PlanOperation, PlanOutput, PlanStep, PlanStepId, QuantityType, RootId,
    Unit, ValueType, compile_output,
};
use millrace_backend::{
    Backend, BatchInputs, Column, Destination, EvalError, InputColumn, OutputColumn, PrepareError,
    Selection,
};
use millrace_numerics::{ArithmeticError, Rational};

const ROOT: RootId = RootId(7);
const DIVISION: ExpressionId = ExpressionId(51);

fn guarded_plan() -> ExecutionPlan {
    // if x > 0 { floor(1 / y) } else { 0 }
    let mut model = ModelBuilder::new();
    let x = OperandIr::Input(InputId(11));
    let y = OperandIr::Input(InputId(17));
    let integer = QuantityType::integer(Unit::Scalar);
    for id in [InputId(11), InputId(17)] {
        model.bind_quantity_column(id, integer).unwrap();
    }
    let result = |n| OperandIr::Expression(ExpressionId(n));
    for (id, expression) in [
        (1, ExpressionIr::Zero(integer)),
        (2, ExpressionIr::One),
        (
            3,
            ExpressionIr::binary(BinaryOperator::Greater, x, result(1)),
        ),
        (
            DIVISION.0,
            ExpressionIr::binary(BinaryOperator::Divide, result(2), y),
        ),
        (4, ExpressionIr::Floor(OperandIr::Expression(DIVISION))),
        (
            5,
            ExpressionIr::If {
                guard: result(3),
                when_true: result(4),
                when_false: result(1),
            },
        ),
    ] {
        model
            .define_expression(ExpressionId(id), expression)
            .unwrap();
    }
    model.declare_output(ROOT, ExpressionId(5)).unwrap();
    compile_output(model.as_ir(), ROOT).unwrap()
}

fn inputs(selection: Selection<'_>) -> BatchInputs<'_> {
    BatchInputs {
        instances: &[InstanceId(44), InstanceId(12), InstanceId(72)],
        columns: &[
            InputColumn {
                id: ColumnId(11),
                values: Column::Integer(&[0, 1, 1]),
            },
            InputColumn {
                id: ColumnId(17),
                values: Column::Integer(&[0, -2, 0]),
            },
        ],
        selection,
    }
}

fn output(values: &mut [i64]) -> OutputColumn<'_> {
    OutputColumn {
        root: ROOT,
        values: Destination::Integer(values),
    }
}

#[test]
fn inactive_zero_divisors_and_first_active_fault_across_widths() {
    let plan = guarded_plan();
    for width in super::cases::WIDTHS {
        let rows: Vec<_> = (0..width).map(|i| i % 2).collect();
        for backend in backends() {
            let prepared = backend.prepare(&plan, target(width)).unwrap();
            let mut worker = prepared.create_worker();
            let mut values = vec![42; width];
            worker
                .evaluate(inputs(Selection::Sparse(&rows)), &mut [output(&mut values)])
                .unwrap();
            let saved = values.clone();
            assert!(
                values
                    .iter()
                    .zip(&rows)
                    .all(|(&v, &row)| v == -(row as i64))
            );
            for lane in [0, 63, width - 1] {
                let mut bad = rows.clone();
                bad[lane] = 2;
                let error =
                    worker.evaluate(inputs(Selection::Sparse(&bad)), &mut [output(&mut values)]);
                assert_eq!(
                    error,
                    Err(EvalError::Arithmetic {
                        instance: InstanceId(72),
                        root: ROOT,
                        expression: DIVISION,
                        reason: ArithmeticError::DivisionByZero,
                    })
                );
                assert_eq!(values, saved);
            }
        }
    }
}

#[test]
fn active_fault_has_source_and_instance_and_leaves_no_writes() {
    for backend in backends() {
        check_active_fault(backend);
    }
}

fn check_active_fault(backend: &dyn Backend) {
    let plan = guarded_plan();
    let prepared = backend.prepare(&plan, target(3)).unwrap();
    let mut worker = prepared.create_worker();
    let mut values = [42; 3];
    let failure = worker.evaluate(
        inputs(Selection::Sparse(&[1, 0, 2])),
        &mut [output(&mut values)],
    );
    assert_eq!(
        failure,
        Err(EvalError::Arithmetic {
            instance: InstanceId(72),
            root: ROOT,
            expression: DIVISION,
            reason: ArithmeticError::DivisionByZero
        })
    );
    assert_eq!(values, [42; 3]);
    worker
        .evaluate(
            inputs(Selection::Sparse(&[1, 0])),
            &mut [output(&mut values)],
        )
        .unwrap();
    assert_eq!(values, [-1, 0, 42]);
    let mut fresh = prepared.create_worker();
    fresh
        .evaluate(
            inputs(Selection::Dense { start: 0, count: 2 }),
            &mut [output(&mut values)],
        )
        .unwrap();
    assert_eq!(values, [0, -1, 42]);
}

#[test]
fn batch_bounds_and_destinations_are_checked_before_writes() {
    for backend in backends() {
        check_batch_layout(backend);
    }
}

fn check_batch_layout(backend: &dyn Backend) {
    let plan = guarded_plan();
    let prepared = backend.prepare(&plan, target(2)).unwrap();
    let mut worker = prepared.create_worker();
    let mut values = [99; 2];
    let dense = inputs(Selection::Dense { start: 0, count: 2 });
    assert_eq!(
        worker.evaluate(
            inputs(Selection::Sparse(&[0, 1, 2])),
            &mut [output(&mut values)]
        ),
        Err(EvalError::TooManyLanes {
            requested: 3,
            capacity: 2
        })
    );
    assert_eq!(
        worker.evaluate(
            inputs(Selection::Sparse(&[0, 3])),
            &mut [output(&mut values)]
        ),
        Err(EvalError::InvalidRow { lane: 1 })
    );
    assert_eq!(
        worker.evaluate(dense, &mut [output(&mut values[..1])]),
        Err(EvalError::OutputLayout { root: ROOT })
    );
    let mut columns = dense.columns.to_vec();
    columns.swap(0, 1);
    assert_eq!(
        worker.evaluate(
            BatchInputs {
                columns: &columns,
                ..dense
            },
            &mut [output(&mut values)]
        ),
        Err(EvalError::InputLayout {
            column: ColumnId(11)
        })
    );
    assert_eq!(values, [99; 2]);
}

#[test]
fn incompatible_plan_and_impossible_scratch_are_rejected_at_preparation() {
    for backend in backends() {
        check_invalid_preparation(backend);
    }
}

fn check_invalid_preparation(backend: &dyn Backend) {
    let plan = ExecutionPlan::from_parts(
        Box::new([]),
        Box::new([PlanStep {
            source: ExpressionId(99),
            ty: ValueType::Boolean,
            operation: PlanOperation::One,
        }]),
        Box::new([PlanOutput {
            root: ROOT,
            step: PlanStepId(0),
        }]),
    )
    .unwrap();
    assert!(matches!(
        backend.prepare(&plan, target(1)),
        Err(PrepareError::UnsupportedStep(ExpressionId(99)))
    ));
    assert!(matches!(
        backend.prepare(&fund_plan(), target(usize::MAX)),
        Err(PrepareError::ScratchTooLarge)
    ));
}

#[test]
fn selected_input_domains_are_checked_even_before_a_guard() {
    for backend in backends() {
        check_input_domains(backend);
    }
}

fn check_input_domains(backend: &dyn Backend) {
    let plan = super::fund_plan();
    let prepared = backend.prepare(&plan, target(2)).unwrap();
    let columns: Vec<_> = plan
        .inputs()
        .iter()
        .filter_map(|input| {
            let millrace::BindingSource::Column(id) = input.binding.source else {
                return None;
            };
            let values = match input.id {
                super::fund::OPEN => Column::Boolean(&[false, false]),
                super::fund::LOT_SIZE => Column::Integer(&[1, 0]),
                _ => Column::Integer(&[1, 1]),
            };
            Some(InputColumn { id, values })
        })
        .collect();
    let mut amounts = [Rational::from(1)];
    let mut lots = [-1];
    let mut shares = [-1];
    let [a, b, c] = super::fund::OUTPUTS;
    let mut destinations = [
        OutputColumn {
            root: a,
            values: Destination::Rational(&mut amounts),
        },
        OutputColumn {
            root: b,
            values: Destination::Integer(&mut lots),
        },
        OutputColumn {
            root: c,
            values: Destination::Integer(&mut shares),
        },
    ];
    let mut worker = prepared.create_worker();
    let batch = BatchInputs {
        columns: &columns,
        instances: &[InstanceId(20), InstanceId(30)],
        selection: Selection::Sparse(&[0]),
    };
    worker.evaluate(batch, &mut destinations).unwrap();
    let invalid = BatchInputs {
        selection: Selection::Sparse(&[1]),
        ..batch
    };
    assert_eq!(
        worker.evaluate(invalid, &mut destinations),
        Err(EvalError::InvalidInput {
            instance: InstanceId(30),
            input: super::fund::LOT_SIZE,
            reason: millrace::InputDomainError::InvalidLotSize
        })
    );
}

#[test]
fn deep_shared_graph_uses_bounded_stack_and_memoised_results() {
    for backend in backends() {
        check_shared_graph(backend);
    }
}

fn check_shared_graph(backend: &dyn Backend) {
    let ty = QuantityType::integer(Unit::Scalar);
    let mut steps = vec![PlanStep {
        source: ExpressionId(0),
        ty: ty.into(),
        operation: PlanOperation::Zero(ty),
    }];
    for i in 1..=20_000 {
        let operand = millrace::PlanOperand::Result(PlanStepId(i - 1));
        steps.push(PlanStep {
            source: ExpressionId(i as u64),
            ty: ty.into(),
            operation: PlanOperation::Binary {
                op: BinaryOperator::Add,
                left: operand,
                right: operand,
            },
        });
    }
    let plan = ExecutionPlan::from_parts(
        Box::new([]),
        steps.into_boxed_slice(),
        Box::new([PlanOutput {
            root: ROOT,
            step: PlanStepId(20_000),
        }]),
    )
    .unwrap();
    let prepared = backend.prepare(&plan, target(1)).unwrap();
    let mut values = [42];
    prepared
        .create_worker()
        .evaluate(
            BatchInputs {
                instances: &[InstanceId(91)],
                columns: &[],
                selection: Selection::Sparse(&[0]),
            },
            &mut [output(&mut values)],
        )
        .unwrap();
    assert_eq!(values, [0]);
}

#[test]
fn integer_and_rational_overflow_report_the_failing_primitive() {
    for backend in backends() {
        check_overflow(backend);
    }
}

fn check_overflow(backend: &dyn Backend) {
    for ty in [
        QuantityType::integer(Unit::Scalar),
        QuantityType::rational(Unit::Scalar),
    ] {
        let mut model = ModelBuilder::new();
        let id = InputId(44);
        model.bind_quantity_column(id, ty).unwrap();
        let x = OperandIr::Input(id);
        let source = ExpressionId(98);
        model
            .define_expression(source, ExpressionIr::binary(BinaryOperator::Add, x, x))
            .unwrap();
        model.declare_output(ROOT, source).unwrap();
        let plan = compile_output(model.as_ir(), ROOT).unwrap();
        let prepared = backend.prepare(&plan, target(1)).unwrap();
        let mut integers = [0];
        let mut ratios = [Rational::from(0)];
        let values = if ty == QuantityType::integer(Unit::Scalar) {
            Destination::Integer(&mut integers)
        } else {
            Destination::Rational(&mut ratios)
        };
        let batch = BatchInputs {
            instances: &[InstanceId(11)],
            columns: &[InputColumn {
                id: ColumnId(44),
                values: Column::Integer(&[i64::MAX]),
            }],
            selection: Selection::Sparse(&[0]),
        };
        let result = prepared
            .create_worker()
            .evaluate(batch, &mut [OutputColumn { root: ROOT, values }]);
        assert_eq!(
            result,
            Err(EvalError::Arithmetic {
                instance: InstanceId(11),
                root: ROOT,
                expression: source,
                reason: ArithmeticError::Overflow
            })
        );
    }
}
