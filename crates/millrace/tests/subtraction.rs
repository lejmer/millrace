use millrace::{
    BinaryOp, CompileError, Currency, DuplicateInput, DuplicateRoot, Expression, ExpressionId,
    InputId, InstrumentId, Model, NumberDomain, Operand, Operation, QuantityType, RootId,
    SemanticError, Unit, Value, compile,
};

const DIFFERENCE: ExpressionId = ExpressionId(99);
const ADJUSTMENT_B: RootId = RootId(1);
const TARGET_B: InputId = InputId(42);
const CURRENT_B: InputId = InputId(17);
const SEK: QuantityType = QuantityType {
    domain: NumberDomain::Rational,
    unit: Unit::Money(Currency::SEK),
};
const EUR: QuantityType = QuantityType {
    unit: Unit::Money(Currency::EUR),
    ..SEK
};

fn subtraction(left: InputId, right: InputId) -> Model {
    let mut model = Model::new();
    model.output(ADJUSTMENT_B, DIFFERENCE).unwrap();
    model
        .define(
            DIFFERENCE,
            Expression::binary(
                BinaryOp::Subtract,
                Operand::Input(left),
                Operand::Input(right),
            ),
        )
        .unwrap();
    model
}

#[test]
fn subtraction_preserves_operand_order_quantity_and_sources() {
    let mut model = subtraction(TARGET_B, CURRENT_B);
    model.bind(CURRENT_B, SEK).unwrap();
    model.bind(InputId(99), EUR).unwrap();
    model.bind(TARGET_B, SEK).unwrap();

    let plan = compile(model.ir(), ADJUSTMENT_B).unwrap();
    let step = plan.steps()[plan.outputs()[0].value.index()];
    let Operation::Binary {
        op: BinaryOp::Subtract,
        left: Value::Input(left),
        right: Value::Input(right),
    } = step.operation
    else {
        panic!("expected subtraction of two input slots");
    };
    assert_eq!(step.source, DIFFERENCE);
    assert_eq!(step.ty, SEK.into());
    assert_eq!(plan.inputs().len(), 2);
    assert_eq!(plan.inputs()[left.index()].id, TARGET_B);
    assert_eq!(plan.inputs()[right.index()].id, CURRENT_B);

    let mut reordered = subtraction(TARGET_B, CURRENT_B);
    reordered.bind(TARGET_B, SEK).unwrap();
    reordered.bind(CURRENT_B, SEK).unwrap();
    assert_eq!(compile(reordered.ir(), ADJUSTMENT_B).unwrap(), plan);
}

#[test]
fn two_uses_of_one_input_share_a_slot() {
    let mut model = subtraction(TARGET_B, TARGET_B);
    model.bind(TARGET_B, SEK).unwrap();
    let plan = compile(model.ir(), ADJUSTMENT_B).unwrap();
    let Operation::Binary {
        left: Value::Input(left),
        right: Value::Input(right),
        ..
    } = plan.steps()[0].operation
    else {
        panic!("expected two input references");
    };
    assert_eq!(plan.inputs().len(), 1);
    assert_eq!(left, right);
    assert_eq!(plan.inputs()[left.index()].id, TARGET_B);
}

#[test]
fn currency_mismatch_identifies_the_root_and_both_typed_inputs() {
    let mut model = subtraction(TARGET_B, CURRENT_B);
    model.bind(TARGET_B, SEK).unwrap();
    model.bind(CURRENT_B, EUR).unwrap();
    let error = compile(model.ir(), ADJUSTMENT_B).unwrap_err();
    assert_eq!(
        error,
        CompileError::Invalid {
            root: ADJUSTMENT_B,
            expression: DIFFERENCE,

            reason: SemanticError::TypeMismatch {
                op: BinaryOp::Subtract,
                left: (Operand::Input(TARGET_B), SEK.into()),
                right: (Operand::Input(CURRENT_B), EUR.into())
            }
        }
    );
    let message = error.to_string();
    for detail in ["RootId(1)", "InputId(42)", "InputId(17)", "SEK", "EUR"] {
        assert!(message.contains(detail), "{message}");
    }
}

#[test]
fn missing_inputs_are_reported_in_operand_order_and_can_be_bound_later() {
    let mut model = subtraction(TARGET_B, CURRENT_B);
    for input in [TARGET_B, CURRENT_B] {
        let error = compile(model.ir(), ADJUSTMENT_B).unwrap_err();
        assert_eq!(
            error,
            CompileError::UnboundInput {
                root: ADJUSTMENT_B,
                expression: DIFFERENCE,
                input
            }
        );
        let message = error.to_string();
        assert!(message.contains(&format!("{input:?}")));
        assert!(message.contains("RootId(1)"));
        model.bind(input, SEK).unwrap();
    }
    compile(model.ir(), ADJUSTMENT_B).unwrap();
}

#[test]
fn duplicate_declaration_keeps_the_first_type() {
    let mut model = subtraction(TARGET_B, CURRENT_B);
    model.bind(TARGET_B, SEK).unwrap();
    assert_eq!(model.bind(TARGET_B, EUR), Err(DuplicateInput(TARGET_B)));
    model.bind(CURRENT_B, SEK).unwrap();
    compile(model.ir(), ADJUSTMENT_B).unwrap();
}

#[test]
fn subtraction_checks_dimension_instrument_and_number_domain() {
    let shares_a = QuantityType {
        unit: Unit::Shares(InstrumentId(10)),
        ..SEK
    };
    let shares_b = QuantityType {
        unit: Unit::Shares(InstrumentId(20)),
        ..SEK
    };
    let integer_sek = QuantityType {
        domain: NumberDomain::Integer,
        ..SEK
    };
    for (left, right) in [(SEK, shares_a), (shares_a, shares_b), (SEK, integer_sek)] {
        let mut model = subtraction(TARGET_B, CURRENT_B);
        model.bind(TARGET_B, left).unwrap();
        model.bind(CURRENT_B, right).unwrap();
        assert!(matches!(
            compile(model.ir(), ADJUSTMENT_B),
            Err(CompileError::Invalid {
                reason: SemanticError::TypeMismatch { .. },
                ..
            })
        ));
    }
}

#[test]
fn results_share_declarations_and_compile_independently() {
    let reverse = RootId(2);
    let mut model = subtraction(TARGET_B, CURRENT_B);
    model.bind(TARGET_B, SEK).unwrap();
    model.bind(CURRENT_B, SEK).unwrap();
    model
        .define(
            ExpressionId(102),
            Expression::binary(
                BinaryOp::Subtract,
                Operand::Input(CURRENT_B),
                Operand::Input(TARGET_B),
            ),
        )
        .unwrap();
    model
        .define(
            ExpressionId(103),
            Expression::binary(
                BinaryOp::Subtract,
                Operand::Input(InputId(101)),
                Operand::Input(TARGET_B),
            ),
        )
        .unwrap();

    model.output(reverse, ExpressionId(102)).unwrap();
    model.output(RootId(3), ExpressionId(103)).unwrap();
    let forward_plan = compile(model.ir(), ADJUSTMENT_B).unwrap();
    let reverse_plan = compile(model.ir(), reverse).unwrap();
    assert_eq!(forward_plan.outputs()[0].root, ADJUSTMENT_B);
    assert_eq!(
        forward_plan
            .inputs()
            .iter()
            .map(|i| i.id)
            .collect::<Vec<_>>(),
        [TARGET_B, CURRENT_B]
    );
    assert_eq!(reverse_plan.outputs()[0].root, reverse);
    assert_eq!(
        reverse_plan
            .inputs()
            .iter()
            .map(|i| i.id)
            .collect::<Vec<_>>(),
        [CURRENT_B, TARGET_B]
    );
    assert_eq!(
        compile(model.ir(), RootId(3)),
        Err(CompileError::UnboundInput {
            root: RootId(3),
            expression: ExpressionId(103),
            input: InputId(101),
        })
    );
}

#[test]
fn unknown_root_is_distinct_from_an_unbound_input() {
    let model = subtraction(TARGET_B, CURRENT_B);
    let unknown = RootId(9);
    assert_eq!(
        compile(model.ir(), unknown),
        Err(CompileError::UnknownRoot(unknown))
    );
}

#[test]
fn duplicate_root_preserves_the_original_expression() {
    let mut model = subtraction(TARGET_B, CURRENT_B);
    let replacement = Expression::binary(
        BinaryOp::Subtract,
        Operand::Input(CURRENT_B),
        Operand::Input(TARGET_B),
    );
    assert_eq!(
        model.output(ADJUSTMENT_B, ExpressionId(200)),
        Err(DuplicateRoot(ADJUSTMENT_B))
    );
    assert_eq!(model.ir().roots.get(&ADJUSTMENT_B), Some(&DIFFERENCE));
    assert_eq!(
        model.define(DIFFERENCE, replacement),
        Err(millrace::DuplicateExpression(DIFFERENCE))
    );
    assert_eq!(
        model.ir().expressions.get(&DIFFERENCE),
        Some(&Expression::binary(
            BinaryOp::Subtract,
            Operand::Input(TARGET_B),
            Operand::Input(CURRENT_B)
        ))
    );
}
