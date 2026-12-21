#[path = "../examples/rebalance/fund.rs"]
mod fund;

use millrace::{
    BinaryOp, ColumnId, Currency, DomainError, InstanceError, Operation, QuantityType, Scalar,
    Unit, Value, compile, compile_outputs,
};

#[test]
fn one_plan_preserves_the_three_outputs_and_the_venue_guard() {
    let model = fund::model().unwrap();
    let plan = compile_outputs(model.ir(), &fund::OUTPUTS).unwrap();
    assert_eq!(plan, compile_outputs(model.ir(), &fund::OUTPUTS).unwrap());
    assert_eq!(plan.outputs().len(), 3);
    let output = |index: usize| {
        let out = plan.outputs()[index];
        assert_eq!(out.root, fund::OUTPUTS[index]);
        let step = plan.steps()[out.value.index()];
        assert_eq!(model.ir().roots[&out.root], step.source);
        step
    };
    let adjustment = output(0);
    assert_eq!(
        adjustment.ty,
        QuantityType::rational(Unit::Money(Currency::SEK)).into()
    );
    assert!(matches!(
        adjustment.operation,
        Operation::Binary {
            op: BinaryOp::Subtract,
            ..
        }
    ));
    let lots = output(1);
    assert_eq!(lots.ty, QuantityType::integer(Unit::Lots(fund::B)).into());
    let Operation::Branch {
        guard: Value::Input(guard),
        when_true: Value::Result(open),
        when_false: Value::Result(closed),
    } = lots.operation
    else {
        panic!("submitted lots must preserve the venue branch");
    };
    let input = plan.inputs()[guard.index()];
    assert_eq!(input.id, fund::OPEN);
    let reference = input.assumption.unwrap();
    let premise = model.ir().assumptions.get(reference.id).unwrap();
    assert_eq!(premise.name, "access.open");
    assert_eq!(reference, premise.reference);
    assert!(matches!(
        plan.steps()[closed.index()].operation,
        Operation::Zero(_)
    ));
    let Operation::Floor(Value::Result(ratio)) = plan.steps()[open.index()].operation else {
        panic!("round only after computing the exact ratio");
    };
    let fractional = plan.steps()[ratio.index()];
    assert_eq!(
        fractional.ty,
        QuantityType::rational(Unit::Lots(fund::B)).into()
    );
    assert!(matches!(
        fractional.operation,
        Operation::Binary {
            op: BinaryOp::Divide,
            ..
        }
    ));
    let shares = output(2);
    assert_eq!(
        shares.ty,
        QuantityType::integer(Unit::Shares(fund::B)).into()
    );
    let Operation::Binary {
        op: BinaryOp::Multiply,
        left: Value::Result(count),
        right: Value::Input(grid),
    } = shares.operation
    else {
        panic!("expected submitted lots times grid");
    };
    assert_eq!(count, plan.outputs()[1].value);
    assert_eq!(plan.inputs()[grid.index()].id, fund::LOT_SIZE);
    assert_eq!(
        plan.steps()
            .iter()
            .filter(|s| s.source == fund::ADJUSTMENT)
            .count(),
        1
    );
    let desired = compile(model.ir(), fund::OUTPUTS[0]).unwrap();
    for input in desired.inputs() {
        assert!(![fund::OPEN, fund::PRICE, fund::LOT_SIZE].contains(&input.id));
    }
}

#[test]
fn one_schema_accepts_all_fixture_instances_and_rejects_bad_lot_columns() {
    let model = fund::model().unwrap();
    let plan = compile_outputs(model.ir(), &fund::OUTPUTS).unwrap();
    let fixture = include_str!("../../../docs/fixtures/rebalance.csv");
    let mut count = 0;
    for row in fixture.lines().skip(1) {
        let fields: Vec<_> = row.split(',').collect();
        let number = |i: usize| fields[i].parse::<i64>().unwrap();
        // Expected results are reserved for M1.3. Never bind them as inputs.
        let values = [
            Scalar::Integer(number(1)),
            Scalar::Ratio {
                numerator: number(2),
                denominator: 10_000,
            },
            Scalar::Ratio {
                numerator: number(3),
                denominator: 10_000,
            },
            Scalar::Ratio {
                numerator: number(4),
                denominator: number(5),
            },
            Scalar::Integer(number(6)),
            Scalar::Integer(number(7)),
            Scalar::Boolean(fields[8].parse().unwrap()),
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
                Some(Scalar::Integer(invalid))
            } else if column.0 == fund::OPEN.0 {
                Some(Scalar::Boolean(false))
            } else {
                Some(Scalar::Integer(1))
            }
        });
        assert_eq!(
            result,
            Err(InstanceError::InvalidValue {
                input: fund::LOT_SIZE,
                column: grid,
                reason: DomainError::InvalidLotSize
            })
        );
    }
    assert!(matches!(
        plan.validate_instance(|_| None),
        Err(InstanceError::MissingColumn { .. })
    ));
}
