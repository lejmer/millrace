use millrace::{
    CompileError, Currency, DuplicateInput, Input, InputId, InstrumentId, Model, NumberDomain,
    Operation, QuantityType, RootId, TypeMismatch, Unit,
};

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

#[test]
fn subtraction_preserves_operand_order_quantity_and_sources() {
    let mut model = Model::subtract(ADJUSTMENT_B, TARGET_B, CURRENT_B);
    model.bind(CURRENT_B, SEK).unwrap();
    model.bind(InputId(99), EUR).unwrap();
    model.bind(TARGET_B, SEK).unwrap();

    let plan = model.compile().unwrap();
    let Operation::Subtract {
        left,
        right,
        quantity,
    } = plan.operation();
    assert_eq!(plan.root(), ADJUSTMENT_B);
    assert_eq!(quantity, SEK);
    assert_eq!(plan.inputs().len(), 2);
    assert_eq!(plan.inputs()[left.index()], TARGET_B);
    assert_eq!(plan.inputs()[right.index()], CURRENT_B);

    let mut reordered = Model::subtract(ADJUSTMENT_B, TARGET_B, CURRENT_B);
    reordered.bind(TARGET_B, SEK).unwrap();
    reordered.bind(CURRENT_B, SEK).unwrap();
    assert_eq!(reordered.compile().unwrap(), plan);
}

#[test]
fn two_uses_of_one_input_share_a_slot() {
    let mut model = Model::subtract(ADJUSTMENT_B, TARGET_B, TARGET_B);
    model.bind(TARGET_B, SEK).unwrap();
    let plan = model.compile().unwrap();
    let Operation::Subtract { left, right, .. } = plan.operation();
    assert_eq!(plan.inputs(), &[TARGET_B]);
    assert_eq!(left, right);
    assert_eq!(plan.inputs()[left.index()], TARGET_B);
}

#[test]
fn currency_mismatch_identifies_the_root_and_both_typed_inputs() {
    let mut model = Model::subtract(ADJUSTMENT_B, TARGET_B, CURRENT_B);
    model.bind(TARGET_B, SEK).unwrap();
    model.bind(CURRENT_B, EUR).unwrap();
    let error = model.compile().unwrap_err();
    assert_eq!(
        error,
        CompileError::TypeMismatch(TypeMismatch {
            root: ADJUSTMENT_B,
            left: Input {
                id: TARGET_B,
                quantity: SEK
            },
            right: Input {
                id: CURRENT_B,
                quantity: EUR
            },
        })
    );
    let message = error.to_string();
    for detail in ["RootId(1)", "InputId(42)", "InputId(17)", "SEK", "EUR"] {
        assert!(message.contains(detail), "{message}");
    }
}

#[test]
fn missing_inputs_are_reported_in_operand_order_and_can_be_bound_later() {
    let mut model = Model::subtract(ADJUSTMENT_B, TARGET_B, CURRENT_B);
    for input in [TARGET_B, CURRENT_B] {
        let error = model.compile().unwrap_err();
        assert_eq!(
            error,
            CompileError::UnboundInput {
                root: ADJUSTMENT_B,
                input
            }
        );
        let message = error.to_string();
        assert!(message.contains(&format!("{input:?}")));
        assert!(message.contains("RootId(1)"));
        model.bind(input, SEK).unwrap();
    }
    model.compile().unwrap();
}

#[test]
fn duplicate_declaration_keeps_the_first_type() {
    let mut model = Model::subtract(ADJUSTMENT_B, TARGET_B, CURRENT_B);
    model.bind(TARGET_B, SEK).unwrap();
    assert_eq!(model.bind(TARGET_B, EUR), Err(DuplicateInput(TARGET_B)));
    model.bind(CURRENT_B, SEK).unwrap();
    model.compile().unwrap();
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
        let mut model = Model::subtract(ADJUSTMENT_B, TARGET_B, CURRENT_B);
        model.bind(TARGET_B, left).unwrap();
        model.bind(CURRENT_B, right).unwrap();
        assert!(matches!(
            model.compile(),
            Err(CompileError::TypeMismatch(_))
        ));
    }
}
