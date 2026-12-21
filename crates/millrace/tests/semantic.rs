#[path = "../examples/rebalance/fund.rs"]
mod fund;

use millrace::{
    BinaryOperator, CompileError, ExpressionId, ExpressionIr, InputId, InputIr, ModelBuilder,
    ModelIr, OperandIr, QuantityType, RootId, ScalarValue, Unit, ValueFact, analyze_values,
    compile_output, compile_outputs, lower_to_execution_plan, validate_outputs,
};

#[test]
fn two_outputs_share_one_expression_and_preserve_both_uses() {
    let mut model = ModelBuilder::new();
    let id = ExpressionId(75);
    let roots = [RootId(9), RootId(2)];
    model.define_expression(id, ExpressionIr::One).unwrap();
    for root in roots {
        model.declare_output(root, id).unwrap();
    }
    let selection = validate_outputs(model.as_ir(), &roots).unwrap();
    assert_eq!(
        selection.dependencies().roots(),
        &[(roots[0], id), (roots[1], id)]
    );
    assert_eq!(
        selection.expression_type(id),
        Some(QuantityType::rational(Unit::Scalar).into())
    );
    let plan = lower_to_execution_plan(&selection);
    assert_eq!(plan.steps().len(), 1);
    assert_eq!(plan.steps()[0].source, id);
    assert_eq!(plan.outputs()[0].root, roots[0]);
    assert_eq!(plan.outputs()[1].root, roots[1]);
    assert_eq!(plan.outputs()[0].step, plan.outputs()[1].step);
    assert_eq!(plan, compile_outputs(model.as_ir(), &roots).unwrap());
}

#[test]
fn direct_ir_and_builder_share_validation_and_diagnostics() {
    let mut model = ModelBuilder::new();
    let root = RootId(1);
    let id = ExpressionId(201);
    let input = InputId(3);
    model.declare_output(root, id).unwrap();
    assert_eq!(
        compile_output(model.as_ir(), root),
        Err(CompileError::UnknownExpression {
            root,
            expression: id
        })
    );
    let expr = ExpressionIr::Floor(OperandIr::Input(input));
    model.define_expression(id, expr).unwrap();
    let mut direct = ModelIr::default();
    direct.roots.insert(root, id);
    direct.expressions.insert(id, expr);
    let expected = CompileError::UnboundInput {
        root,
        expression: id,
        input,
    };
    assert_eq!(compile_output(model.as_ir(), root), Err(expected));
    assert_eq!(compile_output(&direct, root), Err(expected));
    model
        .bind_quantity_column(input, QuantityType::rational(Unit::Scalar))
        .unwrap();
    direct.inputs.insert(input, model.as_ir().inputs[&input]);
    assert_eq!(
        compile_output(&direct, root).unwrap(),
        compile_output(model.as_ir(), root).unwrap()
    );
}

#[test]
fn lot_cost_is_positive_on_valid_rows_and_keeps_both_revisions() {
    let model = fund::build_model().unwrap();
    let selection = validate_outputs(model.as_ir(), &fund::OUTPUTS).unwrap();
    let facts = analyze_values(&selection);
    assert_eq!(
        facts.get(OperandIr::Expression(fund::COST)),
        Some(ValueFact::Positive)
    );
    let operands: Vec<_> = facts.direct_operands(fund::COST).unwrap().collect();
    assert_eq!(
        operands,
        [
            OperandIr::Input(fund::PRICE),
            OperandIr::Input(fund::LOT_SIZE)
        ]
    );
    for input in [fund::PRICE, fund::LOT_SIZE] {
        let index = selection.dependencies().input_index(input).unwrap();
        let premise = facts.selection().resolved_inputs()[index]
            .assumption
            .unwrap();
        assert_eq!(
            model.as_ir().inputs[&input],
            InputIr::Assumption(premise.id)
        );
        assert_eq!(
            premise,
            model.as_ir().assumptions.get(premise.id).unwrap().reference
        );
    }
    let desired = validate_outputs(model.as_ir(), &[fund::OUTPUTS[0]]).unwrap();
    assert_eq!(desired.expression_type(fund::COST), None);
    assert_eq!(
        facts.get(OperandIr::Expression(fund::COST)),
        Some(ValueFact::Positive)
    );
}

#[test]
fn a_fact_from_one_arm_does_not_escape_the_guard() {
    let mut model = ModelBuilder::new();
    let one = ExpressionId(1);
    let zero = ExpressionId(2);
    let guard = ExpressionId(3);
    let choice = ExpressionId(4);
    let root = RootId(10);
    model
        .bind_quantity_column(InputId(1), QuantityType::rational(Unit::Scalar))
        .unwrap();
    model.define_expression(one, ExpressionIr::One).unwrap();
    model
        .define_expression(
            zero,
            ExpressionIr::Zero(QuantityType::rational(Unit::Scalar)),
        )
        .unwrap();
    model
        .define_expression(
            guard,
            ExpressionIr::binary(
                BinaryOperator::Greater,
                OperandIr::Input(InputId(1)),
                OperandIr::Expression(zero),
            ),
        )
        .unwrap();
    model
        .define_expression(
            choice,
            ExpressionIr::If {
                guard: OperandIr::Expression(guard),
                when_true: OperandIr::Expression(one),
                when_false: OperandIr::Expression(zero),
            },
        )
        .unwrap();
    model.declare_output(root, choice).unwrap();
    let selection = validate_outputs(model.as_ir(), &[root]).unwrap();
    let facts = analyze_values(&selection);
    assert_eq!(
        facts.get(OperandIr::Expression(one)),
        Some(ValueFact::Exact(ScalarValue::Integer(1)))
    );
    assert_eq!(
        facts.get(OperandIr::Expression(choice)),
        Some(ValueFact::Unknown)
    );
    assert_eq!(
        facts.direct_operands(choice).unwrap().next(),
        Some(OperandIr::Expression(guard))
    );
}
