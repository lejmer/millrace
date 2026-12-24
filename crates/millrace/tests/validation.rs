use millrace::{
    AssumptionId, BinaryOperator, BindingError, BindingSource, ColumnId, CompileError, Currency,
    ExpressionId, ExpressionIr, InputAccess, InputBinding, InputDomainError, InputId, InputIr,
    InstrumentId, ModelBuilder, OperandIr, OperationId, PlanOperand, PlanOperation, QuantityType,
    RootId, ScalarValue, SemanticError, Unit, ValueType, compile_output, compile_outputs,
};

const X: InputId = InputId(1);
const Y: InputId = InputId(2);
const EXPR: ExpressionId = ExpressionId(101);
fn build_model_with_output() -> ModelBuilder {
    let mut model = ModelBuilder::new();
    model.declare_output(OUT, EXPR).unwrap();
    model
}
const OUT: RootId = RootId(1);
const RATIO: QuantityType = QuantityType::rational(Unit::Scalar);

fn branch_expression() -> ExpressionIr {
    ExpressionIr::If {
        guard: OperandIr::Input(X),
        when_true: OperandIr::Input(Y),
        when_false: OperandIr::Input(Y),
    }
}

#[test]
fn rejects_zero_negative_and_fractional_fixed_lot_sizes() {
    let grid = Unit::SharesPerLot(InstrumentId(2));
    for (quantity, value) in [
        (QuantityType::integer(grid), ScalarValue::Integer(0)),
        (QuantityType::integer(grid), ScalarValue::Integer(-2)),
        (
            QuantityType::rational(grid),
            ScalarValue::Ratio {
                numerator: 3,
                denominator: 2,
            },
        ),
    ] {
        let mut model = build_model_with_output();
        model
            .declare_input(
                X,
                InputIr::Direct(InputBinding {
                    ty: quantity.into(),
                    source: BindingSource::Fixed(value),
                    access: InputAccess::Readable,
                }),
            )
            .unwrap();
        model
            .define_expression(EXPR, ExpressionIr::Floor(OperandIr::Input(X)))
            .unwrap();
        assert_eq!(
            compile_output(model.as_ir(), OUT),
            Err(CompileError::InvalidBinding {
                input: X,
                root: OUT,
                site: millrace::InputSite::Expression(EXPR),
                assumption: None,
                reason: BindingError::InvalidValue(InputDomainError::InvalidLotSize)
            })
        );
    }
}

#[test]
fn rejects_cross_instrument_cost_and_currency_mismatch() {
    let price = QuantityType::rational(Unit::Price(Currency::SEK, InstrumentId(1)));
    let grid = QuantityType::integer(Unit::SharesPerLot(InstrumentId(2)));
    let cash = QuantityType::rational(Unit::Money(Currency::EUR));
    for (a, op, b) in [
        (price, BinaryOperator::Multiply, grid),
        (cash, BinaryOperator::Divide, price),
    ] {
        let mut model = build_model_with_output();
        model.bind_quantity_column(X, a).unwrap();
        model.bind_quantity_column(Y, b).unwrap();
        model
            .define_expression(
                EXPR,
                ExpressionIr::binary(op, OperandIr::Input(X), OperandIr::Input(Y)),
            )
            .unwrap();
        assert!(matches!(
            compile_output(model.as_ir(), OUT),
            Err(CompileError::Invalid {
                reason: SemanticError::TypeMismatch { .. },
                ..
            })
        ));
    }
}

#[test]
fn an_inactive_branch_cannot_hide_a_restricted_read() {
    let mut model = build_model_with_output();
    model
        .declare_input(
            X,
            InputIr::Direct(InputBinding {
                ty: ValueType::Boolean,
                source: BindingSource::Fixed(ScalarValue::Boolean(false)),
                access: InputAccess::Readable,
            }),
        )
        .unwrap();
    model
        .declare_input(
            Y,
            InputIr::Direct(InputBinding {
                ty: RATIO.into(),
                source: BindingSource::Column(ColumnId(7)),
                access: InputAccess::Restricted,
            }),
        )
        .unwrap();
    model
        .define_expression(ExpressionId(2), ExpressionIr::One)
        .unwrap();
    model
        .define_expression(
            EXPR,
            ExpressionIr::If {
                guard: OperandIr::Input(X),
                when_true: OperandIr::Input(Y),
                when_false: OperandIr::Expression(ExpressionId(2)),
            },
        )
        .unwrap();
    assert!(matches!(
        compile_output(model.as_ir(), OUT),
        Err(CompileError::InvalidBinding {
            input: Y,
            reason: BindingError::AccessDenied,
            ..
        })
    ));
}

#[test]
fn guard_and_both_alternatives_are_checked() {
    let mut model = build_model_with_output();
    model.bind_quantity_column(X, RATIO).unwrap();
    model.bind_quantity_column(Y, RATIO).unwrap();
    model.define_expression(EXPR, branch_expression()).unwrap();
    assert!(matches!(
        compile_output(model.as_ir(), OUT),
        Err(CompileError::Invalid {
            reason: SemanticError::InvalidGuard(..),
            ..
        })
    ));
    let mut model = build_model_with_output();
    model
        .declare_input(
            X,
            InputIr::Direct(InputBinding::column(ColumnId(8), ValueType::Boolean)),
        )
        .unwrap();
    model.bind_quantity_column(Y, RATIO).unwrap();
    model
        .define_expression(
            EXPR,
            ExpressionIr::If {
                guard: OperandIr::Input(X),
                when_true: OperandIr::Input(X),
                when_false: OperandIr::Input(Y),
            },
        )
        .unwrap();
    assert!(matches!(
        compile_output(model.as_ir(), OUT),
        Err(CompileError::Invalid {
            reason: SemanticError::BranchTypes(..),
            ..
        })
    ));
}

#[test]
fn division_obligation_is_local_to_the_positive_arm() {
    let mut model = build_model_with_output();
    model.bind_quantity_column(X, RATIO).unwrap();
    let zero = ExpressionId(2);
    let positive = ExpressionId(3);
    let quotient_id = ExpressionId(4);
    model
        .define_expression(zero, ExpressionIr::Zero(RATIO))
        .unwrap();
    model
        .define_expression(
            positive,
            ExpressionIr::binary(
                BinaryOperator::Greater,
                OperandIr::Input(X),
                OperandIr::Expression(zero),
            ),
        )
        .unwrap();
    model
        .define_expression(
            quotient_id,
            ExpressionIr::binary(
                BinaryOperator::Divide,
                OperandIr::Input(X),
                OperandIr::Input(X),
            ),
        )
        .unwrap();
    model
        .define_expression(
            EXPR,
            ExpressionIr::If {
                guard: OperandIr::Expression(positive),
                when_true: OperandIr::Expression(quotient_id),
                when_false: OperandIr::Expression(zero),
            },
        )
        .unwrap();
    let plan = compile_output(model.as_ir(), OUT).unwrap();
    let PlanOperation::Branch {
        guard: PlanOperand::Result(g),
        when_true: PlanOperand::Result(t),
        when_false: PlanOperand::Result(f),
    } = plan.steps()[plan.outputs()[0].step.index()].operation
    else {
        panic!("expected an explicit guarded choice");
    };
    assert_eq!(plan.steps()[g.index()].source, positive);
    assert_eq!(plan.steps()[t.index()].source, quotient_id);
    assert_eq!(plan.steps()[f.index()].source, zero);
    plan.validate_instance(|_| Some(ScalarValue::Integer(0)))
        .unwrap();
}

#[test]
fn unsupported_operations_and_dangling_premises_fail_before_execution() {
    let mut model = build_model_with_output();
    let id = OperationId(55);
    model
        .define_expression(
            EXPR,
            ExpressionIr::Custom {
                id,
                version: 3,
                argument: OperandIr::Input(X),
            },
        )
        .unwrap();
    assert_eq!(
        compile_output(model.as_ir(), OUT),
        Err(CompileError::Unsupported {
            root: OUT,
            expression: EXPR,
            id,
            version: 3
        })
    );
    model
        .declare_input(
            X,
            InputIr::Assumption(millrace::AssumptionRef {
                id: AssumptionId(90),
                revision: 1,
            }),
        )
        .unwrap();
    model.declare_output(RootId(2), ExpressionId(2)).unwrap();
    model
        .define_expression(ExpressionId(2), ExpressionIr::Floor(OperandIr::Input(X)))
        .unwrap();
    assert_eq!(
        compile_output(model.as_ir(), RootId(2)),
        Err(CompileError::InvalidPremise {
            root: RootId(2),
            site: millrace::InputSite::Expression(ExpressionId(2)),
            input: X,
            reference: millrace::AssumptionRef {
                id: AssumptionId(90),
                revision: 1
            },
            reason: millrace::PremiseError::Missing
        })
    );
}

#[test]
fn cyclic_dependencies_and_ambiguous_destinations_are_rejected() {
    let mut model = build_model_with_output();
    model
        .define_expression(
            EXPR,
            ExpressionIr::Floor(OperandIr::Expression(ExpressionId(2))),
        )
        .unwrap();
    model
        .define_expression(
            ExpressionId(2),
            ExpressionIr::Floor(OperandIr::Expression(EXPR)),
        )
        .unwrap();
    assert_eq!(
        compile_output(model.as_ir(), OUT),
        Err(CompileError::Cycle(EXPR))
    );
    model.declare_output(RootId(3), ExpressionId(3)).unwrap();
    model
        .define_expression(ExpressionId(3), ExpressionIr::One)
        .unwrap();
    assert_eq!(
        compile_outputs(model.as_ir(), &[]),
        Err(CompileError::EmptyOutputs)
    );
    assert_eq!(
        compile_outputs(model.as_ir(), &[RootId(3), RootId(3)]),
        Err(CompileError::DuplicateOutput(RootId(3)))
    );
}

#[test]
fn deep_shared_graph_visits_each_definition_once() {
    let mut model = ModelBuilder::new();
    model
        .declare_output(RootId(10_000), ExpressionId(10_000))
        .unwrap();
    model
        .declare_output(RootId(5_000), ExpressionId(5_000))
        .unwrap();
    model
        .define_expression(ExpressionId(1), ExpressionIr::One)
        .unwrap();
    for i in 2..=10_000 {
        let child = OperandIr::Expression(ExpressionId(i - 1));
        model
            .define_expression(
                ExpressionId(i),
                ExpressionIr::binary(BinaryOperator::Add, child, child),
            )
            .unwrap();
    }
    let plan = compile_outputs(model.as_ir(), &[RootId(10_000), RootId(5_000)]).unwrap();
    assert_eq!(plan.steps().len(), 10_000);
}

#[test]
fn a_column_has_one_type_even_across_independent_results() {
    let mut model = ModelBuilder::new();
    let column = ColumnId(8);
    for (input, root, ty) in [
        (X, OUT, RATIO),
        (
            Y,
            RootId(2),
            QuantityType::rational(Unit::Money(Currency::SEK)),
        ),
    ] {
        model
            .declare_input(input, InputIr::Direct(InputBinding::column(column, ty)))
            .unwrap();
        model.declare_output(root, ExpressionId(root.0)).unwrap();
        model
            .define_expression(
                ExpressionId(root.0),
                ExpressionIr::Floor(OperandIr::Input(input)),
            )
            .unwrap();
    }
    assert_eq!(
        compile_outputs(model.as_ir(), &[OUT, RootId(2)]),
        Err(CompileError::ConflictingColumn {
            column,
            first: X,
            second: Y
        })
    );
}

#[test]
fn a_shared_arm_still_records_the_guard() {
    let mut model = build_model_with_output();
    model
        .declare_input(
            X,
            InputIr::Direct(InputBinding::column(ColumnId(11), ValueType::Boolean)),
        )
        .unwrap();
    model.bind_quantity_column(Y, RATIO).unwrap();
    model.define_expression(EXPR, branch_expression()).unwrap();
    let plan = compile_output(model.as_ir(), OUT).unwrap();
    let PlanOperation::Branch {
        guard: PlanOperand::Input(slot),
        when_true,
        when_false,
    } = plan.steps()[0].operation
    else {
        panic!("guard removed from identical alternatives");
    };
    assert_eq!(when_true, when_false);
    assert_eq!(plan.inputs()[slot.index()].id, X);
}

#[test]
fn invalid_column_values_fail_at_binding_time() {
    let column = ColumnId(1);
    let price = InputBinding::column(
        column,
        QuantityType::rational(Unit::Price(Currency::SEK, InstrumentId(1))),
    );
    assert_eq!(
        price.check_value(ScalarValue::Integer(0)),
        Err(InputDomainError::NonPositivePrice)
    );
    assert_eq!(
        price.check_value(ScalarValue::Boolean(true)),
        Err(InputDomainError::WrongType)
    );
    for denominator in [0, -1] {
        assert_eq!(
            price.check_value(ScalarValue::Ratio {
                numerator: 1,
                denominator
            }),
            Err(InputDomainError::NonPositiveDenominator)
        );
    }
}
