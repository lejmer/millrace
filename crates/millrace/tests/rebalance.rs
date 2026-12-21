#[path = "../examples/rebalance/fund.rs"]
mod fund;

use millrace::{
    BinaryOperator, ColumnId, Currency, InputDomainError, InstanceValidationError, PlanOperand,
    PlanOperation, QuantityType, ScalarValue, Unit, compile_output, compile_outputs,
};

#[test]
fn one_plan_preserves_the_three_outputs_and_the_venue_guard() {
    let model = fund::build_model().unwrap();
    let plan = compile_outputs(model.as_ir(), &fund::OUTPUTS).unwrap();
    assert_eq!(
        plan,
        compile_outputs(model.as_ir(), &fund::OUTPUTS).unwrap()
    );
    assert_eq!(plan.outputs().len(), 3);
    let output = |index: usize| {
        let out = plan.outputs()[index];
        assert_eq!(out.root, fund::OUTPUTS[index]);
        let step = plan.steps()[out.step.index()];
        assert_eq!(model.as_ir().roots[&out.root], step.source);
        step
    };
    let adjustment = output(0);
    assert_eq!(
        adjustment.ty,
        QuantityType::rational(Unit::Money(Currency::SEK)).into()
    );
    assert!(matches!(
        adjustment.operation,
        PlanOperation::Binary {
            op: BinaryOperator::Subtract,
            ..
        }
    ));
    let lots = output(1);
    assert_eq!(lots.ty, QuantityType::integer(Unit::Lots(fund::B)).into());
    let PlanOperation::Branch {
        guard: PlanOperand::Input(guard),
        when_true: PlanOperand::Result(open),
        when_false: PlanOperand::Result(closed),
    } = lots.operation
    else {
        panic!("submitted lots must preserve the venue branch");
    };
    let input = plan.inputs()[guard.index()];
    assert_eq!(input.id, fund::OPEN);
    let reference = input.assumption.unwrap();
    let premise = model.as_ir().assumptions.get(reference.id).unwrap();
    assert_eq!(premise.name, "access.open");
    assert_eq!(reference, premise.reference);
    assert!(matches!(
        plan.steps()[closed.index()].operation,
        PlanOperation::Zero(_)
    ));
    let PlanOperation::Floor(PlanOperand::Result(ratio)) = plan.steps()[open.index()].operation
    else {
        panic!("round only after computing the exact ratio");
    };
    let fractional = plan.steps()[ratio.index()];
    assert_eq!(
        fractional.ty,
        QuantityType::rational(Unit::Lots(fund::B)).into()
    );
    assert!(matches!(
        fractional.operation,
        PlanOperation::Binary {
            op: BinaryOperator::Divide,
            ..
        }
    ));
    let shares = output(2);
    assert_eq!(
        shares.ty,
        QuantityType::integer(Unit::Shares(fund::B)).into()
    );
    let PlanOperation::Binary {
        op: BinaryOperator::Multiply,
        left: PlanOperand::Result(count),
        right: PlanOperand::Input(grid),
    } = shares.operation
    else {
        panic!("expected submitted lots times grid");
    };
    assert_eq!(count, plan.outputs()[1].step);
    assert_eq!(plan.inputs()[grid.index()].id, fund::LOT_SIZE);
    assert_eq!(
        plan.steps()
            .iter()
            .filter(|s| s.source == fund::ADJUSTMENT)
            .count(),
        1
    );
    let desired = compile_output(model.as_ir(), fund::OUTPUTS[0]).unwrap();
    for input in desired.inputs() {
        assert!(![fund::OPEN, fund::PRICE, fund::LOT_SIZE].contains(&input.id));
    }
}

#[test]
fn one_schema_accepts_all_fixture_instances_and_rejects_bad_lot_columns() {
    let model = fund::build_model().unwrap();
    let plan = compile_outputs(model.as_ir(), &fund::OUTPUTS).unwrap();
    let fixture = include_str!("../../../docs/fixtures/rebalance.csv");
    let mut count = 0;
    for row in fixture.lines().skip(1) {
        let fields: Vec<_> = row.split(',').collect();
        let number = |i: usize| fields[i].parse::<i64>().unwrap();
        // The reference tests assert expected results separately from binding.
        let values = [
            ScalarValue::Integer(number(1)),
            ScalarValue::Ratio {
                numerator: number(2),
                denominator: 10_000,
            },
            ScalarValue::Ratio {
                numerator: number(3),
                denominator: 10_000,
            },
            ScalarValue::Ratio {
                numerator: number(4),
                denominator: number(5),
            },
            ScalarValue::Integer(number(6)),
            ScalarValue::Integer(number(7)),
            ScalarValue::Boolean(fields[8].parse().unwrap()),
        ];
        plan.validate_instance(|column| values.get(column.0 as usize - 1).copied())
            .unwrap();
        count += 1;
    }
    assert_eq!(count, 13);
    for invalid in [0, -1] {
        let grid = ColumnId(fund::LOT_SIZE.0);
        let result = plan.validate_instance(|column| {
            if column == grid {
                Some(ScalarValue::Integer(invalid))
            } else if column.0 == fund::OPEN.0 {
                Some(ScalarValue::Boolean(false))
            } else {
                Some(ScalarValue::Integer(1))
            }
        });
        assert_eq!(
            result,
            Err(InstanceValidationError::InvalidValue {
                input: fund::LOT_SIZE,
                column: grid,
                reason: InputDomainError::InvalidLotSize
            })
        );
    }
    assert!(matches!(
        plan.validate_instance(|_| None),
        Err(InstanceValidationError::MissingColumn { .. })
    ));
}
