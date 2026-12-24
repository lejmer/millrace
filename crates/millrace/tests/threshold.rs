#[path = "../examples/rebalance/fund.rs"]
mod fund;
#[path = "../examples/rebalance/threshold.rs"]
mod threshold;

use millrace::{
    ArithmeticError, BinaryOperator, BindingSource, BytecodeBackend, Column, ColumnData, ColumnId,
    DerivationRule, Diagnostic, DiagnosticOutcome, ExpressionId, ExpressionIr, InputDomainError,
    InputId, InstanceId, ModelBuilder, OpenReason, OperandIr, PreparedModel, QuantityType,
    Rational, Relation, RootId, ScalarValue, Selection, Target, ThresholdError, ThresholdQuery,
    Unit, ValueType, derive_threshold, lower_to_execution_plan, validate_outputs,
};
use threshold::{background, query};

fn q(n: i64, d: i64) -> Rational {
    Rational::new(n, d).unwrap()
}

#[test]
fn recover_guard_and_exact_boundary_with_source_units_and_revisions() {
    let model = fund::build_model().unwrap();
    let selection = validate_outputs(model.as_ir(), &fund::OUTPUTS).unwrap();
    let fixed = background(10_000_000, 2500);
    let proof = derive_threshold(&selection, query(), &fixed, 64).unwrap();
    assert!(proof.is_complete());
    assert_eq!(proof.query(), query());
    assert_eq!(proof.background(), fixed);
    let DerivationRule::Select {
        guard,
        when_true,
        when_false,
    } = proof.conclusion(0).unwrap().rule
    else {
        panic!("missing guard")
    };
    assert_eq!(guard, OperandIr::Input(fund::OPEN));
    assert_eq!(
        proof.conclusion(when_false).unwrap().rule,
        DerivationRule::Known(false)
    );
    let decision = proof.conclusion(when_true).unwrap();
    assert_eq!(decision.rule, DerivationRule::Input);
    assert_eq!(decision.operand, OperandIr::Input(fund::RETURN_A));
    assert_eq!(decision.relation, Relation::AtLeast);
    assert_eq!(decision.bound.offset, 0.into());
    assert_eq!(decision.bound.coefficient, q(1, 480));
    let i = proof
        .steps()
        .iter()
        .position(|s| s.operand == OperandIr::Expression(fund::ADJUSTMENT))
        .unwrap();
    assert_eq!(
        proof.step_type(i),
        Some(ValueType::Quantity(QuantityType::rational(Unit::Money(
            millrace::Currency::SEK
        ))))
    );
    assert_eq!(proof.steps()[i].bound.at(2.into()).unwrap(), 5000.into());
    let lot = proof
        .selection()
        .resolved_inputs()
        .iter()
        .find(|r| r.id == fund::LOT_SIZE)
        .unwrap();
    assert_eq!(lot.assumption.unwrap().revision, 1);
}

#[test]
fn boundaries_match_the_vm_under_changes_to_the_economic_inputs_and_query() {
    let model = fund::build_model().unwrap();
    let selection = validate_outputs(model.as_ir(), &[query().root]).unwrap();
    let plan = lower_to_execution_plan(&selection);
    let prepared = PreparedModel::prepare(
        &plan,
        &BytecodeBackend {
            instruction_limit: 1024,
        },
        Target {
            max_lanes: 5.try_into().unwrap(),
        },
    )
    .unwrap();
    for (wealth, price, minimum, expected) in [
        (10_000_000, 2500, 1, q(1, 480)),
        (20_000_000, 2500, 1, q(1, 960)),
        (10_000_000, 5000, 1, q(1, 240)),
        (12_000_000, 2700, 3, q(9, 1600)),
    ] {
        let fixed = background(wealth, price);
        let query = ThresholdQuery {
            minimum: minimum.into(),
            ..query()
        };
        let proof = derive_threshold(&selection, query, &fixed, 64).unwrap();
        let DerivationRule::Select {
            when_true,
            when_false,
            ..
        } = proof.steps()[0].rule
        else {
            panic!("guard")
        };
        let test = proof.conclusion(when_true).unwrap();
        assert_eq!(test.bound.coefficient, expected);
        assert_eq!(
            proof.conclusion(when_false).unwrap().rule,
            DerivationRule::Known(false)
        );
        let partial = derive_threshold(&selection, query, &fixed, 2).unwrap();
        let mut pending = partial.open_obligations();
        let open = pending.next().unwrap();
        assert!(pending.next().is_none());
        assert_eq!(open.code().id(), "MR-O001");
        assert_eq!(
            open.sites()[0],
            Some(millrace::DiagnosticSite::Query(query.root))
        );
        assert_eq!(open.outcome(), DiagnosticOutcome::OpenObligation);
        assert_eq!(open.root, query.root);
        assert_eq!(open.step, 0);
        assert_eq!(open.reason, OpenReason::StepLimit);
        assert_eq!(open.max_steps, 2);
        assert_eq!(open.predicate.operand, OperandIr::Expression(fund::LOTS));
        assert_eq!(open.predicate.bound.offset, minimum.into());
        assert_eq!(open.predicate.relation, Relation::AtLeast);
        assert!(proof.open_obligations().next().is_none());
        let mut lots = Vec::new();
        let mut returns = Vec::new();
        let mut access = Vec::new();
        let mut predictions = Vec::new();
        for size in 1..=3 {
            let at = test.bound.at(size.into()).unwrap();
            let delta = q(1, 1_000_000);
            for r in [
                q(-1, 500),
                at.checked_sub(delta).unwrap(),
                at,
                at.checked_add(delta).unwrap(),
            ] {
                for open in [true, false] {
                    lots.push(size);
                    returns.push(r);
                    access.push(open);
                    predictions.push(open && test.relation.holds(r, at));
                }
            }
        }
        let count = predictions.len();
        let ints = |n| ColumnData::Integer(vec![n; count].into_boxed_slice());
        let ratios = |n| ColumnData::Rational(vec![n; count].into_boxed_slice());
        let columns = [
            (fund::WEALTH, ints(wealth)),
            (fund::PRICE, ints(price)),
            (fund::WEIGHT_A, ratios(q(2, 5))),
            (fund::WEIGHT_B, ratios(q(3, 10))),
            (fund::LOT_SIZE, ColumnData::Integer(lots.into_boxed_slice())),
            (
                fund::RETURN_A,
                ColumnData::Rational(returns.into_boxed_slice()),
            ),
            (fund::OPEN, ColumnData::Boolean(access.into_boxed_slice())),
        ]
        .map(|(id, data)| (ColumnId(id.0), data));
        let ids = (1..=count as u64).map(InstanceId).collect();
        let mut run = prepared.start(ids, columns, count).unwrap();
        run.activate(Selection::Dense { start: 0, count }).unwrap();
        let Some(Column::Integer(actual)) = run.latest().unwrap().column(query.root) else {
            panic!("lot counts")
        };
        assert!(actual.iter().map(|n| *n >= minimum).eq(predictions));
    }
}

#[test]
fn fixed_and_column_lots_agree_and_zero_exposure_eliminates_positive_orders() {
    let model = fund::build_with_lot(BindingSource::Fixed(ScalarValue::Integer(2)), 7).unwrap();
    let selection = validate_outputs(model.as_ir(), &[query().root]).unwrap();
    let fixed = background(10_000_000, 2500);
    let query = ThresholdQuery {
        parameter: None,
        ..query()
    };
    let proof = derive_threshold(&selection, query, &fixed, 64).unwrap();
    let DerivationRule::Select { when_true, .. } = proof.steps()[0].rule else {
        panic!("guard")
    };
    let threshold = proof.conclusion(when_true).unwrap();
    assert_eq!(threshold.bound.offset, q(1, 240));
    assert_eq!(threshold.bound.coefficient, 0.into());
    for i in [1, 2] {
        let mut zero = fixed;
        zero[i].1 = ScalarValue::Integer(0);
        let proof = derive_threshold(&selection, query, &zero, 64).unwrap();
        let DerivationRule::Select { when_true, .. } = proof.steps()[0].rule else {
            panic!("guard")
        };
        assert_eq!(
            proof.conclusion(when_true).unwrap().rule,
            DerivationRule::Known(false)
        );
    }
}

#[test]
fn invalid_queries_and_unexplored_cases_are_distinct() {
    let model = fund::build_model().unwrap();
    let selection = validate_outputs(model.as_ir(), &[query().root]).unwrap();
    let err = |q, cols: &[(ColumnId, ScalarValue)]| {
        derive_threshold(&selection, q, cols, 64).err().unwrap()
    };
    assert!(matches!(
        err(
            ThresholdQuery {
                unit: Unit::Scalar,
                ..query()
            },
            &[]
        ),
        ThresholdError::WrongOutputType(_)
    ));
    assert_eq!(
        err(
            ThresholdQuery {
                root: fund::OUTPUTS[0],
                ..query()
            },
            &[]
        ),
        ThresholdError::UnselectedRoot(fund::OUTPUTS[0])
    );
    assert_eq!(
        err(
            ThresholdQuery {
                parameter: Some(fund::OPEN),
                ..query()
            },
            &[]
        ),
        ThresholdError::InvalidParameter(fund::OPEN)
    );
    let price = ColumnId(fund::PRICE.0);
    let lot = ColumnId(fund::LOT_SIZE.0);
    let n = ScalarValue::Integer(1);
    assert_eq!(
        err(query(), &[(price, n), (price, n)]),
        ThresholdError::ConflictingColumn(price)
    );
    assert_eq!(
        err(query(), &[(lot, n)]),
        ThresholdError::ConflictingColumn(lot)
    );
    assert_eq!(
        err(query(), &[(ColumnId(88), n)]),
        ThresholdError::UnknownColumn(ColumnId(88))
    );
    assert_eq!(
        err(query(), &[(price, ScalarValue::Integer(0))]),
        ThresholdError::InvalidColumn(price, InputDomainError::NonPositivePrice)
    );
    let fixed = background(10_000_000, 2500);
    for limit in [1, 2, 3, 7] {
        let proof = derive_threshold(&selection, query(), &fixed, limit).unwrap();
        assert!(!proof.is_complete());
        assert!(proof.steps().len() <= limit);
        assert!(
            proof
                .steps()
                .iter()
                .any(|s| matches!(s.rule, DerivationRule::Open(OpenReason::StepLimit)))
        );
    }
    let proof = derive_threshold(&selection, query(), &[], 64).unwrap();
    assert!(
        proof
            .steps()
            .iter()
            .any(|s| matches!(s.rule, DerivationRule::Open(OpenReason::UnknownSign)))
    );
}

const ROOT: RootId = RootId(42);
const X: OperandIr = OperandIr::Input(InputId(47));
const Y: OperandIr = OperandIr::Input(InputId(82));
fn scalar_model(expression: ExpressionIr) -> ModelBuilder {
    let mut m = ModelBuilder::new();
    for id in [47, 82] {
        m.bind_quantity_column(InputId(id), QuantityType::rational(Unit::Scalar))
            .unwrap();
    }
    m.define_expression(ExpressionId(800), expression).unwrap();
    m.declare_output(ROOT, ExpressionId(800)).unwrap();
    m
}
fn scalar_query() -> ThresholdQuery {
    ThresholdQuery {
        root: ROOT,
        minimum: 1.into(),
        unit: Unit::Scalar,
        parameter: None,
    }
}

#[test]
fn signed_inversion_and_strict_floor_boundaries() {
    for (op, left, right, n, cmp, h) in [
        (
            BinaryOperator::Multiply,
            X,
            Y,
            -2,
            Relation::AtMost,
            q(-1, 2),
        ),
        (
            BinaryOperator::Multiply,
            Y,
            X,
            -2,
            Relation::AtMost,
            q(-1, 2),
        ),
        (BinaryOperator::Divide, X, Y, -2, Relation::AtMost, q(-2, 1)),
        (BinaryOperator::Subtract, Y, X, 3, Relation::AtMost, q(2, 1)),
        (BinaryOperator::Add, Y, X, 3, Relation::AtLeast, q(-2, 1)),
    ] {
        let model = scalar_model(ExpressionIr::binary(op, left, right));
        let selection = validate_outputs(model.as_ir(), &[ROOT]).unwrap();
        let fixed = [(ColumnId(82), ScalarValue::Integer(n))];
        let proof = derive_threshold(&selection, scalar_query(), &fixed, 16).unwrap();
        let result = proof.conclusion(0).unwrap();
        assert_eq!(
            (result.operand, result.relation, result.bound.offset),
            (X, cmp, h)
        );
    }
    let mut model = scalar_model(ExpressionIr::Floor(X));
    model
        .define_expression(
            ExpressionId(801),
            ExpressionIr::binary(
                BinaryOperator::Multiply,
                OperandIr::Expression(ExpressionId(800)),
                Y,
            ),
        )
        .unwrap();
    model.declare_output(RootId(43), ExpressionId(801)).unwrap();
    let selection = validate_outputs(model.as_ir(), &[ROOT, RootId(43)]).unwrap();
    let fixed = [(ColumnId(82), ScalarValue::Integer(-2))];
    for (root, minimum, relation, expected) in [
        (ROOT, q(-3, 2), Relation::AtLeast, -1),
        (ROOT, q(1, 2), Relation::AtLeast, 1),
        (RootId(43), q(2, 1), Relation::Less, 0),
        (RootId(43), q(1, 1), Relation::Less, 0),
    ] {
        let proof = derive_threshold(
            &selection,
            ThresholdQuery {
                root,
                minimum,
                ..scalar_query()
            },
            &fixed,
            16,
        )
        .unwrap();
        let result = proof.conclusion(0).unwrap();
        assert_eq!(
            (result.relation, result.bound.offset),
            (relation, expected.into())
        );
    }
}

#[test]
fn unknown_sign_nonlinearity_and_arithmetic_failures_leave_the_predicate_open() {
    for (op, y, reason) in [
        (BinaryOperator::Multiply, None, OpenReason::NonAffine),
        (BinaryOperator::Divide, None, OpenReason::UnknownSign),
        (
            BinaryOperator::Divide,
            Some(0),
            OpenReason::Arithmetic(ArithmeticError::DivisionByZero),
        ),
        (
            BinaryOperator::Divide,
            Some(i64::MAX),
            OpenReason::Arithmetic(ArithmeticError::Overflow),
        ),
    ] {
        let model = scalar_model(ExpressionIr::binary(op, X, Y));
        let selection = validate_outputs(model.as_ir(), &[ROOT]).unwrap();
        let fixed: Vec<_> = y
            .into_iter()
            .map(|n| (ColumnId(82), ScalarValue::Integer(n)))
            .collect();
        let proof = derive_threshold(
            &selection,
            ThresholdQuery {
                minimum: 2.into(),
                ..scalar_query()
            },
            &fixed,
            16,
        )
        .unwrap();
        assert_eq!(proof.steps()[0].rule, DerivationRule::Open(reason));
        assert_eq!(
            proof.steps()[0].operand,
            OperandIr::Expression(ExpressionId(800))
        );
        assert!(!proof.is_complete());
    }
}

#[test]
fn closed_guard_does_not_demand_a_failed_arm() {
    let model = fund::build_model().unwrap();
    let selection = validate_outputs(model.as_ir(), &[query().root]).unwrap();
    let mut fixed = background(10_000_000, i64::MAX).to_vec();
    fixed.push((ColumnId(fund::LOT_SIZE.0), ScalarValue::Integer(2)));
    let q = ThresholdQuery {
        parameter: None,
        ..query()
    };
    let proof = derive_threshold(&selection, q, &fixed, 32).unwrap();
    let DerivationRule::Select {
        when_true,
        when_false,
        ..
    } = proof.steps()[0].rule
    else {
        panic!("guard")
    };
    assert!(matches!(
        proof.conclusion(when_true).unwrap().rule,
        DerivationRule::Open(OpenReason::Arithmetic(ArithmeticError::Overflow))
    ));
    assert_eq!(
        proof.conclusion(when_false).unwrap().rule,
        DerivationRule::Known(false)
    );
    fixed.push((ColumnId(fund::OPEN.0), ScalarValue::Boolean(false)));
    let closed = derive_threshold(&selection, q, &fixed, 32).unwrap();
    assert!(closed.is_complete());
    assert_eq!(closed.steps()[0].rule, DerivationRule::Known(false));
}

#[test]
fn shared_uses_reuse_children_only_for_the_same_inequality() {
    let mut m = ModelBuilder::new();
    m.bind_quantity_column(InputId(47), QuantityType::rational(Unit::Scalar))
        .unwrap();
    m.bind_quantity_column(InputId(82), QuantityType::integer(Unit::Scalar))
        .unwrap();
    m.define_expression(ExpressionId(800), ExpressionIr::Floor(X))
        .unwrap();
    let shared = OperandIr::Expression(ExpressionId(800));
    let mut add = |id, op, left, right| {
        let id = ExpressionId(id);
        m.define_expression(id, ExpressionIr::binary(op, left, right))
            .unwrap();
        OperandIr::Expression(id)
    };
    let a = add(801, BinaryOperator::Add, shared, Y);
    let b = add(802, BinaryOperator::Add, Y, shared);
    let c = add(803, BinaryOperator::Subtract, shared, Y);
    let d = add(804, BinaryOperator::Subtract, Y, shared);
    for (i, other) in [b, c, d].into_iter().enumerate() {
        add(805 + i as u64, BinaryOperator::Max, a, other);
    }
    for i in 0..3 {
        m.declare_output(RootId(51 + i), ExpressionId(805 + i))
            .unwrap();
    }
    let selection = validate_outputs(m.as_ir(), &[RootId(51), RootId(52), RootId(53)]).unwrap();
    for (root, minimum, budget, expected) in [
        (51, 1, 6, (Relation::AtLeast, 0)),
        (52, 1, 7, (Relation::AtLeast, 2)),
        (53, 1, 7, (Relation::Less, 1)),
    ] {
        let fixed = [(ColumnId(82), ScalarValue::Integer(1))];
        let proof = derive_threshold(
            &selection,
            ThresholdQuery {
                root: RootId(root),
                minimum: minimum.into(),
                ..scalar_query()
            },
            &fixed,
            budget,
        )
        .unwrap();
        assert!(proof.is_complete());
        let DerivationRule::Either(l, r) = proof.steps()[0].rule else {
            panic!("maximum")
        };
        let left = proof.conclusion(l).unwrap();
        let right = proof.conclusion(r).unwrap();
        assert_eq!(
            (left.relation, left.bound.offset),
            (Relation::AtLeast, 0.into())
        );
        assert_eq!(
            (right.relation, right.bound.offset),
            (expected.0, expected.1.into())
        );
        assert_eq!(std::ptr::eq(left, right), root == 51);
    }
}

#[test]
fn maximum_under_a_negative_factor_requires_both_upper_bounds() {
    let mut m = scalar_model(ExpressionIr::binary(BinaryOperator::Max, X, Y));
    m.bind_quantity_column(InputId(11), QuantityType::rational(Unit::Scalar))
        .unwrap();
    m.define_expression(
        ExpressionId(801),
        ExpressionIr::binary(
            BinaryOperator::Multiply,
            OperandIr::Expression(ExpressionId(800)),
            OperandIr::Input(InputId(11)),
        ),
    )
    .unwrap();
    m.declare_output(RootId(43), ExpressionId(801)).unwrap();
    let selection = validate_outputs(m.as_ir(), &[RootId(43)]).unwrap();
    let fixed = [(ColumnId(11), ScalarValue::Integer(-2))];
    let proof = derive_threshold(
        &selection,
        ThresholdQuery {
            root: RootId(43),
            ..scalar_query()
        },
        &fixed,
        4,
    )
    .unwrap();
    let DerivationRule::Both(l, r) = proof.conclusion(0).unwrap().rule else {
        panic!("maximum")
    };
    for (index, operand) in [(l, X), (r, Y)] {
        let step = proof.conclusion(index).unwrap();
        assert_eq!(
            (step.operand, step.relation, step.bound.offset),
            (operand, Relation::AtMost, q(-1, 2))
        );
    }
}

#[test]
fn a_zero_denominator_cannot_be_hidden_by_a_true_maximum_arm() {
    let mut m = scalar_model(ExpressionIr::binary(BinaryOperator::Divide, X, Y));
    m.define_expression(ExpressionId(801), ExpressionIr::One)
        .unwrap();
    m.define_expression(
        ExpressionId(802),
        ExpressionIr::binary(
            BinaryOperator::Max,
            OperandIr::Expression(ExpressionId(801)),
            OperandIr::Expression(ExpressionId(800)),
        ),
    )
    .unwrap();
    m.declare_output(RootId(43), ExpressionId(802)).unwrap();
    let selection = validate_outputs(m.as_ir(), &[RootId(43)]).unwrap();
    let fixed = [(ColumnId(82), ScalarValue::Integer(0))];
    let proof = derive_threshold(
        &selection,
        ThresholdQuery {
            root: RootId(43),
            ..scalar_query()
        },
        &fixed,
        8,
    )
    .unwrap();
    assert_eq!(
        proof.steps()[0].rule,
        DerivationRule::Open(OpenReason::Arithmetic(ArithmeticError::DivisionByZero))
    );
}

#[test]
fn two_uses_of_a_single_column_share_the_parameter_and_assignment() {
    let mut m = ModelBuilder::new();
    let column = ColumnId(702);
    let binding = millrace::InputBinding::column(column, QuantityType::rational(Unit::Scalar));
    for id in [47, 82] {
        m.declare_input(InputId(id), millrace::InputIr::Direct(binding))
            .unwrap();
    }
    m.define_expression(
        ExpressionId(800),
        ExpressionIr::binary(BinaryOperator::Subtract, X, Y),
    )
    .unwrap();
    m.declare_output(ROOT, ExpressionId(800)).unwrap();
    let selection = validate_outputs(m.as_ir(), &[ROOT]).unwrap();
    let param = derive_threshold(
        &selection,
        ThresholdQuery {
            parameter: Some(InputId(82)),
            ..scalar_query()
        },
        &[],
        8,
    )
    .unwrap();
    let fixed = [(column, ScalarValue::Integer(2))];
    let assigned = derive_threshold(&selection, scalar_query(), &fixed, 8).unwrap();
    for proof in [param, assigned] {
        assert_eq!(proof.steps()[0].rule, DerivationRule::Known(false));
    }
}

#[test]
fn definedness_separates_empty_domains_and_unproved_machine_bounds() {
    use millrace::{DomainError, ThresholdDomain, check_definedness};
    let model = fund::build_model().unwrap();
    let selection = validate_outputs(model.as_ir(), &[query().root]).unwrap();
    let fixed = background(10_000_000, 2500);
    let proof = derive_threshold(&selection, query(), &fixed, 64).unwrap();
    let domain = ThresholdDomain {
        variable: fund::RETURN_A,
        guard: fund::OPEN,
        lower: 0.into(),
        upper: q(1, 100),
        parameters: &[1, 2, 3],
        max_denominator: 1_000_000,
    };
    check_definedness(&proof, domain).unwrap();
    assert_eq!(
        check_definedness(
            &proof,
            ThresholdDomain {
                parameters: &[],
                ..domain
            }
        ),
        Err(DomainError::Empty)
    );
    assert!(matches!(
        check_definedness(
            &proof,
            ThresholdDomain {
                max_denominator: i64::MAX,
                ..domain
            }
        ),
        Err(DomainError::PossibleOverflow(_))
    ));
    assert_eq!(
        check_definedness(
            &proof,
            ThresholdDomain {
                parameters: &[0],
                ..domain
            }
        ),
        Err(DomainError::InvalidParameter(0))
    );
}
