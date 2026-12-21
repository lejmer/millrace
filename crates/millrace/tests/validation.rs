use millrace::Operand::{Expression as Ref, Input as Read};
use millrace::{
    Access, AssumptionId, BinaryOp, Binding, BindingError, ColumnId, CompileError, Currency,
    DomainError, Expression, ExpressionId, Input, InputId, InstrumentId, Model, Operation,
    OperationId, QuantityType, RootId, Scalar, SemanticError, Source, Unit, Value, ValueType,
    compile, compile_outputs,
};

const X: InputId = InputId(1);
const Y: InputId = InputId(2);
const EXPR: ExpressionId = ExpressionId(101);
fn with_result() -> Model {
    let mut model = Model::new();
    model.output(OUT, EXPR).unwrap();
    model
}
const OUT: RootId = RootId(1);
const RATIO: QuantityType = QuantityType::rational(Unit::Scalar);

fn branch() -> Expression {
    Expression::If {
        guard: Read(X),
        when_true: Read(Y),
        when_false: Read(Y),
    }
}

#[test]
fn rejects_zero_negative_and_fractional_fixed_lot_sizes() {
    let grid = Unit::SharesPerLot(InstrumentId(2));
    for (quantity, value) in [
        (QuantityType::integer(grid), Scalar::Integer(0)),
        (QuantityType::integer(grid), Scalar::Integer(-2)),
        (
            QuantityType::rational(grid),
            Scalar::Ratio {
                numerator: 3,
                denominator: 2,
            },
        ),
    ] {
        let mut model = with_result();
        model
            .declare(
                X,
                Input::Direct(Binding {
                    ty: quantity.into(),
                    source: Source::Fixed(value),
                    access: Access::Readable,
                }),
            )
            .unwrap();
        model.define(EXPR, Expression::Floor(Read(X))).unwrap();
        assert_eq!(
            compile(model.ir(), OUT),
            Err(CompileError::InvalidBinding {
                input: X,
                root: OUT,
                expression: EXPR,
                assumption: None,
                reason: BindingError::InvalidValue(DomainError::InvalidLotSize)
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
        (price, BinaryOp::Multiply, grid),
        (cash, BinaryOp::Divide, price),
    ] {
        let mut model = with_result();
        model.bind(X, a).unwrap();
        model.bind(Y, b).unwrap();
        model
            .define(EXPR, Expression::binary(op, Read(X), Read(Y)))
            .unwrap();
        assert!(matches!(
            compile(model.ir(), OUT),
            Err(CompileError::Invalid {
                reason: SemanticError::TypeMismatch { .. },
                ..
            })
        ));
    }
}

#[test]
fn an_inactive_branch_cannot_hide_a_restricted_read() {
    let mut model = with_result();
    model
        .declare(
            X,
            Input::Direct(Binding {
                ty: ValueType::Boolean,
                source: Source::Fixed(Scalar::Boolean(false)),
                access: Access::Readable,
            }),
        )
        .unwrap();
    model
        .declare(
            Y,
            Input::Direct(Binding {
                ty: RATIO.into(),
                source: Source::Column(ColumnId(7)),
                access: Access::Restricted,
            }),
        )
        .unwrap();
    model.define(ExpressionId(2), Expression::One).unwrap();
    model
        .define(
            EXPR,
            Expression::If {
                guard: Read(X),
                when_true: Read(Y),
                when_false: Ref(ExpressionId(2)),
            },
        )
        .unwrap();
    assert!(matches!(
        compile(model.ir(), OUT),
        Err(CompileError::InvalidBinding {
            input: Y,
            reason: BindingError::AccessDenied,
            ..
        })
    ));
}

#[test]
fn guard_and_both_alternatives_are_checked() {
    let mut model = with_result();
    model.bind(X, RATIO).unwrap();
    model.bind(Y, RATIO).unwrap();
    model.define(EXPR, branch()).unwrap();
    assert!(matches!(
        compile(model.ir(), OUT),
        Err(CompileError::Invalid {
            reason: SemanticError::InvalidGuard(..),
            ..
        })
    ));
    let mut model = with_result();
    model
        .declare(
            X,
            Input::Direct(Binding::column(ColumnId(8), ValueType::Boolean)),
        )
        .unwrap();
    model.bind(Y, RATIO).unwrap();
    model
        .define(
            EXPR,
            Expression::If {
                guard: Read(X),
                when_true: Read(X),
                when_false: Read(Y),
            },
        )
        .unwrap();
    assert!(matches!(
        compile(model.ir(), OUT),
        Err(CompileError::Invalid {
            reason: SemanticError::BranchTypes(..),
            ..
        })
    ));
}

#[test]
fn division_obligation_is_local_to_the_positive_arm() {
    let mut model = with_result();
    model.bind(X, RATIO).unwrap();
    let zero = ExpressionId(2);
    let positive = ExpressionId(3);
    let quotient = ExpressionId(4);
    model.define(zero, Expression::Zero(RATIO)).unwrap();
    model
        .define(
            positive,
            Expression::binary(BinaryOp::Greater, Read(X), Ref(zero)),
        )
        .unwrap();
    model
        .define(
            quotient,
            Expression::binary(BinaryOp::Divide, Read(X), Read(X)),
        )
        .unwrap();
    model
        .define(
            EXPR,
            Expression::If {
                guard: Ref(positive),
                when_true: Ref(quotient),
                when_false: Ref(zero),
            },
        )
        .unwrap();
    let plan = compile(model.ir(), OUT).unwrap();
    let Operation::Branch {
        guard: Value::Result(g),
        when_true: Value::Result(t),
        when_false: Value::Result(f),
    } = plan.steps()[plan.outputs()[0].value.index()].operation
    else {
        panic!("expected an explicit guarded choice");
    };
    assert_eq!(plan.steps()[g.index()].source, positive);
    assert_eq!(plan.steps()[t.index()].source, quotient);
    assert_eq!(plan.steps()[f.index()].source, zero);
    plan.validate_instance(|_| Some(Scalar::Integer(0)))
        .unwrap();
}

#[test]
fn unsupported_operations_and_dangling_premises_fail_before_execution() {
    let mut model = with_result();
    let id = OperationId(55);
    model
        .define(
            EXPR,
            Expression::Custom {
                id,
                version: 3,
                argument: Read(X),
            },
        )
        .unwrap();
    assert_eq!(
        compile(model.ir(), OUT),
        Err(CompileError::Unsupported {
            root: OUT,
            expression: EXPR,
            id,
            version: 3
        })
    );
    model
        .declare(X, Input::Assumption(AssumptionId(90)))
        .unwrap();
    model.output(RootId(2), ExpressionId(2)).unwrap();
    model
        .define(ExpressionId(2), Expression::Floor(Read(X)))
        .unwrap();
    assert_eq!(
        compile(model.ir(), RootId(2)),
        Err(CompileError::UnknownAssumption {
            root: RootId(2),
            expression: ExpressionId(2),
            input: X,
            id: AssumptionId(90)
        })
    );
}

#[test]
fn cyclic_dependencies_and_ambiguous_destinations_are_rejected() {
    let mut model = with_result();
    model
        .define(EXPR, Expression::Floor(Ref(ExpressionId(2))))
        .unwrap();
    model
        .define(ExpressionId(2), Expression::Floor(Ref(EXPR)))
        .unwrap();
    assert_eq!(compile(model.ir(), OUT), Err(CompileError::Cycle(EXPR)));
    model.output(RootId(3), ExpressionId(3)).unwrap();
    model.define(ExpressionId(3), Expression::One).unwrap();
    assert_eq!(
        compile_outputs(model.ir(), &[]),
        Err(CompileError::EmptyOutputs)
    );
    assert_eq!(
        compile_outputs(model.ir(), &[RootId(3), RootId(3)]),
        Err(CompileError::DuplicateOutput(RootId(3)))
    );
}

#[test]
fn deep_shared_graph_visits_each_definition_once() {
    let mut model = Model::new();
    model.output(RootId(10_000), ExpressionId(10_000)).unwrap();
    model.output(RootId(5_000), ExpressionId(5_000)).unwrap();
    model.define(ExpressionId(1), Expression::One).unwrap();
    for i in 2..=10_000 {
        let child = Ref(ExpressionId(i - 1));
        model
            .define(
                ExpressionId(i),
                Expression::binary(BinaryOp::Add, child, child),
            )
            .unwrap();
    }
    let plan = compile_outputs(model.ir(), &[RootId(10_000), RootId(5_000)]).unwrap();
    assert_eq!(plan.steps().len(), 10_000);
}

#[test]
fn a_column_has_one_type_even_across_independent_results() {
    let mut model = Model::new();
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
            .declare(input, Input::Direct(Binding::column(column, ty)))
            .unwrap();
        model.output(root, ExpressionId(root.0)).unwrap();
        model
            .define(ExpressionId(root.0), Expression::Floor(Read(input)))
            .unwrap();
    }
    assert_eq!(
        compile_outputs(model.ir(), &[OUT, RootId(2)]),
        Err(CompileError::ConflictingColumn {
            column,
            first: X,
            second: Y
        })
    );
}

#[test]
fn a_shared_arm_still_records_the_guard() {
    let mut model = with_result();
    model
        .declare(
            X,
            Input::Direct(Binding::column(ColumnId(11), ValueType::Boolean)),
        )
        .unwrap();
    model.bind(Y, RATIO).unwrap();
    model.define(EXPR, branch()).unwrap();
    let plan = compile(model.ir(), OUT).unwrap();
    let Operation::Branch {
        guard: Value::Input(slot),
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
    let price = Binding::column(
        column,
        QuantityType::rational(Unit::Price(Currency::SEK, InstrumentId(1))),
    );
    assert_eq!(
        price.check_value(Scalar::Integer(0)),
        Err(DomainError::NonPositivePrice)
    );
    assert_eq!(
        price.check_value(Scalar::Boolean(true)),
        Err(DomainError::WrongType)
    );
    for denominator in [0, -1] {
        assert_eq!(
            price.check_value(Scalar::Ratio {
                numerator: 1,
                denominator
            }),
            Err(DomainError::NonPositiveDenominator)
        );
    }
}
