#[path = "../examples/rebalance/fund.rs"]
mod fund;

use millrace::{
    BinaryOp, CompileError, Expression, ExpressionId, Input, InputId, Knowledge, Model, ModelIr,
    Operand, QuantityType, RootId, Scalar, Unit, analyze, analyze_values, compile, compile_outputs,
    lower,
};

#[test]
fn two_outputs_share_one_expression_and_preserve_both_uses() {
    let mut model = Model::new();
    let id = ExpressionId(75);
    let roots = [RootId(9), RootId(2)];
    model.define(id, Expression::One).unwrap();
    for root in roots {
        model.output(root, id).unwrap();
    }
    let checked = analyze(model.ir(), &roots).unwrap();
    assert_eq!(checked.graph().roots(), &[(roots[0], id), (roots[1], id)]);
    assert_eq!(
        checked.type_of(id),
        Some(QuantityType::rational(Unit::Scalar).into())
    );
    let plan = lower(&checked);
    assert_eq!(plan.steps().len(), 1);
    assert_eq!(plan.steps()[0].source, id);
    assert_eq!(plan.outputs()[0].root, roots[0]);
    assert_eq!(plan.outputs()[1].root, roots[1]);
    assert_eq!(plan.outputs()[0].value, plan.outputs()[1].value);
    assert_eq!(plan, compile_outputs(model.ir(), &roots).unwrap());
}

#[test]
fn direct_ir_and_builder_share_validation_and_diagnostics() {
    let mut model = Model::new();
    let root = RootId(1);
    let id = ExpressionId(201);
    let input = InputId(3);
    model.output(root, id).unwrap();
    assert_eq!(
        compile(model.ir(), root),
        Err(CompileError::UnknownExpression {
            root,
            expression: id
        })
    );
    let expr = Expression::Floor(Operand::Input(input));
    model.define(id, expr).unwrap();
    let mut direct = ModelIr::default();
    direct.roots.insert(root, id);
    direct.expressions.insert(id, expr);
    let expected = CompileError::UnboundInput {
        root,
        expression: id,
        input,
    };
    assert_eq!(compile(model.ir(), root), Err(expected));
    assert_eq!(compile(&direct, root), Err(expected));
    model
        .bind(input, QuantityType::rational(Unit::Scalar))
        .unwrap();
    direct.inputs.insert(input, model.ir().inputs[&input]);
    assert_eq!(
        compile(&direct, root).unwrap(),
        compile(model.ir(), root).unwrap()
    );
}

#[test]
fn lot_cost_is_positive_on_valid_rows_and_keeps_both_revisions() {
    let model = fund::model().unwrap();
    let checked = analyze(model.ir(), &fund::OUTPUTS).unwrap();
    let facts = analyze_values(&checked);
    assert_eq!(
        facts.get(Operand::Expression(fund::COST)),
        Some(Knowledge::Positive)
    );
    let operands: Vec<_> = facts.premises(fund::COST).unwrap().collect();
    assert_eq!(
        operands,
        [Operand::Input(fund::PRICE), Operand::Input(fund::LOT_SIZE)]
    );
    for input in [fund::PRICE, fund::LOT_SIZE] {
        let index = checked.graph().input_index(input).unwrap();
        let premise = facts.checked().bindings()[index].assumption.unwrap();
        assert_eq!(model.ir().inputs[&input], Input::Assumption(premise.id));
        assert_eq!(
            premise,
            model.ir().assumptions.get(premise.id).unwrap().reference
        );
    }
    let desired = analyze(model.ir(), &[fund::OUTPUTS[0]]).unwrap();
    assert_eq!(desired.type_of(fund::COST), None);
    assert_eq!(
        facts.get(Operand::Expression(fund::COST)),
        Some(Knowledge::Positive)
    );
}

#[test]
fn a_fact_from_one_arm_does_not_escape_the_guard() {
    let mut model = Model::new();
    let one = ExpressionId(1);
    let zero = ExpressionId(2);
    let guard = ExpressionId(3);
    let choice = ExpressionId(4);
    let root = RootId(10);
    model
        .bind(InputId(1), QuantityType::rational(Unit::Scalar))
        .unwrap();
    model.define(one, Expression::One).unwrap();
    model
        .define(zero, Expression::Zero(QuantityType::rational(Unit::Scalar)))
        .unwrap();
    model
        .define(
            guard,
            Expression::binary(
                BinaryOp::Greater,
                Operand::Input(InputId(1)),
                Operand::Expression(zero),
            ),
        )
        .unwrap();
    model
        .define(
            choice,
            Expression::If {
                guard: Operand::Expression(guard),
                when_true: Operand::Expression(one),
                when_false: Operand::Expression(zero),
            },
        )
        .unwrap();
    model.output(root, choice).unwrap();
    let checked = analyze(model.ir(), &[root]).unwrap();
    let facts = analyze_values(&checked);
    assert_eq!(
        facts.get(Operand::Expression(one)),
        Some(Knowledge::Exact(Scalar::Integer(1)))
    );
    assert_eq!(
        facts.get(Operand::Expression(choice)),
        Some(Knowledge::Unknown)
    );
    assert_eq!(
        facts.premises(choice).unwrap().next(),
        Some(Operand::Expression(guard))
    );
}
