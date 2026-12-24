use millrace::{
    BinaryOperator, CompileError, Currency, DuplicateInput, DuplicateRoot, ExpressionId,
    ExpressionIr, InputId, InstrumentId, ModelBuilder, NumberDomain, OperandIr, PlanOperand,
    PlanOperation, QuantityType, RootId, SemanticError, Unit, compile_output,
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

fn build_subtraction_model(left: InputId, right: InputId) -> ModelBuilder {
    let mut model = ModelBuilder::new();
    model.declare_output(ADJUSTMENT_B, DIFFERENCE).unwrap();
    model
        .define_expression(
            DIFFERENCE,
            ExpressionIr::binary(
                BinaryOperator::Subtract,
                OperandIr::Input(left),
                OperandIr::Input(right),
            ),
        )
        .unwrap();
    model
}

#[test]
fn subtraction_preserves_operand_order_quantity_and_sources() {
    let mut model = build_subtraction_model(TARGET_B, CURRENT_B);
    model.bind_quantity_column(CURRENT_B, SEK).unwrap();
    model.bind_quantity_column(InputId(99), EUR).unwrap();
    model.bind_quantity_column(TARGET_B, SEK).unwrap();

    let plan = compile_output(model.as_ir(), ADJUSTMENT_B).unwrap();
    let step = plan.steps()[plan.outputs()[0].step.index()];
    let PlanOperation::Binary {
        op: BinaryOperator::Subtract,
        left: PlanOperand::Input(left),
        right: PlanOperand::Input(right),
    } = step.operation
    else {
        panic!("expected subtraction of two input slots");
    };
    assert_eq!(step.source, DIFFERENCE);
    assert_eq!(step.ty, SEK.into());
    assert_eq!(plan.inputs().len(), 2);
    assert_eq!(plan.inputs()[left.index()].id, TARGET_B);
    assert_eq!(plan.inputs()[right.index()].id, CURRENT_B);

    let mut reordered = build_subtraction_model(TARGET_B, CURRENT_B);
    reordered.bind_quantity_column(TARGET_B, SEK).unwrap();
    reordered.bind_quantity_column(CURRENT_B, SEK).unwrap();
    assert_eq!(
        compile_output(reordered.as_ir(), ADJUSTMENT_B).unwrap(),
        plan
    );
}

#[test]
fn two_uses_of_one_input_share_a_slot() {
    let mut model = build_subtraction_model(TARGET_B, TARGET_B);
    model.bind_quantity_column(TARGET_B, SEK).unwrap();
    let plan = compile_output(model.as_ir(), ADJUSTMENT_B).unwrap();
    let PlanOperation::Binary {
        left: PlanOperand::Input(left),
        right: PlanOperand::Input(right),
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
    let mut model = build_subtraction_model(TARGET_B, CURRENT_B);
    model.bind_quantity_column(TARGET_B, SEK).unwrap();
    model.bind_quantity_column(CURRENT_B, EUR).unwrap();
    let error = compile_output(model.as_ir(), ADJUSTMENT_B).unwrap_err();
    assert_eq!(
        error,
        CompileError::Invalid {
            root: ADJUSTMENT_B,
            expression: DIFFERENCE,

            reason: SemanticError::TypeMismatch {
                op: BinaryOperator::Subtract,
                left: (OperandIr::Input(TARGET_B), SEK.into()),
                right: (OperandIr::Input(CURRENT_B), EUR.into())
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
    let mut model = build_subtraction_model(TARGET_B, CURRENT_B);
    for input in [TARGET_B, CURRENT_B] {
        let error = compile_output(model.as_ir(), ADJUSTMENT_B).unwrap_err();
        assert_eq!(
            error,
            CompileError::UnboundInput {
                root: ADJUSTMENT_B,
                site: millrace::InputSite::Expression(DIFFERENCE),
                input
            }
        );
        let message = error.to_string();
        assert!(message.contains(&format!("{input:?}")));
        assert!(message.contains("RootId(1)"));
        model.bind_quantity_column(input, SEK).unwrap();
    }
    compile_output(model.as_ir(), ADJUSTMENT_B).unwrap();
}

#[test]
fn duplicate_declaration_keeps_the_first_type() {
    let mut model = build_subtraction_model(TARGET_B, CURRENT_B);
    model.bind_quantity_column(TARGET_B, SEK).unwrap();
    assert_eq!(
        model.bind_quantity_column(TARGET_B, EUR),
        Err(DuplicateInput(TARGET_B))
    );
    model.bind_quantity_column(CURRENT_B, SEK).unwrap();
    compile_output(model.as_ir(), ADJUSTMENT_B).unwrap();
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
        let mut model = build_subtraction_model(TARGET_B, CURRENT_B);
        model.bind_quantity_column(TARGET_B, left).unwrap();
        model.bind_quantity_column(CURRENT_B, right).unwrap();
        assert!(matches!(
            compile_output(model.as_ir(), ADJUSTMENT_B),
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
    let mut model = build_subtraction_model(TARGET_B, CURRENT_B);
    model.bind_quantity_column(TARGET_B, SEK).unwrap();
    model.bind_quantity_column(CURRENT_B, SEK).unwrap();
    model
        .define_expression(
            ExpressionId(102),
            ExpressionIr::binary(
                BinaryOperator::Subtract,
                OperandIr::Input(CURRENT_B),
                OperandIr::Input(TARGET_B),
            ),
        )
        .unwrap();
    model
        .define_expression(
            ExpressionId(103),
            ExpressionIr::binary(
                BinaryOperator::Subtract,
                OperandIr::Input(InputId(101)),
                OperandIr::Input(TARGET_B),
            ),
        )
        .unwrap();

    model.declare_output(reverse, ExpressionId(102)).unwrap();
    model.declare_output(RootId(3), ExpressionId(103)).unwrap();
    let forward_plan = compile_output(model.as_ir(), ADJUSTMENT_B).unwrap();
    let reverse_plan = compile_output(model.as_ir(), reverse).unwrap();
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
        compile_output(model.as_ir(), RootId(3)),
        Err(CompileError::UnboundInput {
            root: RootId(3),
            site: millrace::InputSite::Expression(ExpressionId(103)),
            input: InputId(101),
        })
    );
}

#[test]
fn unknown_root_is_distinct_from_an_unbound_input() {
    let model = build_subtraction_model(TARGET_B, CURRENT_B);
    let unknown = RootId(9);
    assert_eq!(
        compile_output(model.as_ir(), unknown),
        Err(CompileError::UnknownRoot(unknown))
    );
}

#[test]
fn duplicate_root_preserves_the_original_expression() {
    let mut model = build_subtraction_model(TARGET_B, CURRENT_B);
    let replacement = ExpressionIr::binary(
        BinaryOperator::Subtract,
        OperandIr::Input(CURRENT_B),
        OperandIr::Input(TARGET_B),
    );
    assert_eq!(
        model.declare_output(ADJUSTMENT_B, ExpressionId(200)),
        Err(DuplicateRoot(ADJUSTMENT_B))
    );
    assert_eq!(model.as_ir().roots.get(&ADJUSTMENT_B), Some(&DIFFERENCE));
    assert_eq!(
        model.define_expression(DIFFERENCE, replacement),
        Err(millrace::DuplicateExpression(DIFFERENCE))
    );
    assert_eq!(
        model.as_ir().expressions.get(&DIFFERENCE),
        Some(&ExpressionIr::binary(
            BinaryOperator::Subtract,
            OperandIr::Input(TARGET_B),
            OperandIr::Input(CURRENT_B)
        ))
    );
}
