use super::{VM, backends, cases::fixture, fund, fund_plan, target};
use millrace::{
    AssumptionId, BindingSource, ColumnData, ColumnId, ComparisonError, Destination, InstanceId,
    Observable::{Positive, Value},
    OperandIr, PreparedModel, RESULT_VERSION, RealisedOperation,
    ScalarValue::{Boolean, Integer, Ratio},
    Selection, compile_outputs, project_results,
};

const LOT: AssumptionId = AssumptionId(fund::LOT_SIZE.0);

#[test]
fn lot_change_distinguishes_cost_quantity_and_presence_on_realised_paths() {
    let plan = fund_plan();
    for backend in backends() {
        let model = PreparedModel::prepare(&plan, backend, target(3)).unwrap();
        let (p, _) = fixture(13);
        let mut replacement = p.clone();
        replacement.lot_size.fill(2);
        let mut a = p.start(&model, 3);
        let mut b = replacement.start(&model, 3);
        let rows = Selection::Sparse(&[10, 6, 7]);
        a.activate(rows).unwrap();
        b.activate(rows).unwrap();
        // Mutating the live population must not change the comparison.
        let Some(Destination::Integer(live)) = b.input_mut(ColumnId(fund::LOT_SIZE.0)) else {
            panic!("lot sizes")
        };
        live.fill(1);
        let x = project_results(&a, RESULT_VERSION).unwrap();
        let y = project_results(&b, RESULT_VERSION).unwrap();
        let [adjustment, lots, shares] = fund::OUTPUTS;
        for (i, ore, counts, units, presence) in [
            (0, 6000, [2, 1], [2, 2], [true, true]),
            (1, 4800, [1, 0], [1, 0], [true, false]),
            (2, 4800, [0, 0], [0, 0], [false, false]),
        ] {
            let pair = x.compare(&y, i, LOT).unwrap();
            assert_eq!(pair.premise.map(|p| p.reference.id), [LOT; 2]);
            assert_eq!(pair.premise.map(|p| p.reference.revision), [1, 1]);
            assert_eq!(pair.premise.map(|p| p.value), [Integer(1), Integer(2)]);
            assert_eq!(
                pair.observe(Value(adjustment)).unwrap(),
                [Ratio {
                    numerator: ore,
                    denominator: 1
                }; 2]
            );
            assert_eq!(pair.observe(Value(lots)).unwrap(), counts.map(Integer));
            assert_eq!(pair.observe(Value(shares)).unwrap(), units.map(Integer));
            assert_eq!(pair.observe(Positive(lots)).unwrap(), presence.map(Boolean));
            assert_eq!(pair.first_effect, (i != 2).then_some(fund::COST));
            for (decision, cost) in [(&pair.left, 2500), (&pair.right, 5000)] {
                let step = |id| decision.steps.iter().find(|step| step.expression == id);
                if i == 2 {
                    assert!(step(fund::COST).is_none());
                    assert!(matches!(
                        step(fund::LOTS).unwrap().operation,
                        RealisedOperation::Branch {
                            guard: OperandIr::Input(fund::OPEN),
                            taken: false,
                            ..
                        }
                    ));
                    assert!(decision.inputs.iter().all(|r| r.input != fund::PRICE));
                } else {
                    assert_eq!(
                        step(fund::COST).unwrap().value,
                        Ratio {
                            numerator: cost,
                            denominator: 1
                        }
                    );
                }
            }
        }
    }
}

#[test]
fn fixed_lot_revisions_have_evidence_without_a_column_or_a_realised_read() {
    let plans = [1, 2].map(|size| {
        let m = fund::build_with_lot(BindingSource::Fixed(Integer(size)), size as u32).unwrap();
        compile_outputs(m.as_ir(), &[fund::OUTPUTS[1]]).unwrap()
    });
    let models = plans
        .each_ref()
        .map(|plan| PreparedModel::prepare(plan, &VM, target(1)).unwrap());
    let [a, b] = models.each_ref().map(|model| {
        let (p, _) = fixture(11);
        let columns = [
            ColumnData::Integer(p.wealth.into()),
            ColumnData::Rational(p.a.into()),
            ColumnData::Rational(p.b.into()),
            ColumnData::Rational(p.returns.into()),
            ColumnData::Integer(p.price.into()),
            ColumnData::Boolean(p.open.into()),
        ];
        let mut run = model
            .start(
                p.ids,
                [1, 2, 3, 4, 5, 7].into_iter().map(ColumnId).zip(columns),
                2,
            )
            .unwrap();
        run.activate(Selection::Sparse(&[10, 7])).unwrap();
        run
    });
    let x = project_results(&a, RESULT_VERSION).unwrap();
    let y = project_results(&b, RESULT_VERSION).unwrap();
    let open = x.compare(&y, 0, LOT).unwrap();
    assert_eq!(open.premise.map(|p| p.reference.revision), [1, 2]);
    assert_eq!(open.first_effect, Some(fund::COST));
    assert_eq!(
        open.observe(Value(fund::OUTPUTS[1])).unwrap(),
        [Integer(2), Integer(1)]
    );
    for decision in [&open.left, &open.right] {
        assert!(
            decision
                .inputs
                .iter()
                .any(|r| r.input == fund::LOT_SIZE && r.column.is_none())
        );
    }
    let closed = x.compare(&y, 1, LOT).unwrap();
    assert_eq!(closed.first_effect, None);
    assert_eq!(closed.premise.map(|p| p.value), [Integer(1), Integer(2)]);
    for decision in [&closed.left, &closed.right] {
        assert!(decision.inputs.iter().all(|r| r.input != fund::LOT_SIZE));
    }
}

#[test]
fn branch_choice_counts_even_when_both_arms_return_zero() {
    let plan = fund_plan();
    let model = PreparedModel::prepare(&plan, &VM, target(2)).unwrap();
    let (a, _) = fixture(1);
    let mut b = a.clone();
    b.open[0] = false;
    let [left, right] = [a, b].map(|p| {
        let mut run = p.start(&model, 1);
        run.activate(Selection::Dense { start: 0, count: 1 })
            .unwrap();
        run
    });
    let a = project_results(&left, RESULT_VERSION).unwrap();
    let b = project_results(&right, RESULT_VERSION).unwrap();
    let change = a.compare(&b, 0, AssumptionId(fund::OPEN.0)).unwrap();
    assert_eq!(change.first_effect, Some(fund::LOTS));
    assert_eq!(
        change.observe(Positive(fund::OUTPUTS[1])).unwrap(),
        [Boolean(false); 2]
    );
    assert_eq!(
        a.compare(&b, 0, LOT),
        Err(ComparisonError::OtherChange(fund::OPEN))
    );
}

#[test]
fn unrelated_changes_and_different_instances_cannot_be_attributed_to_the_lot() {
    let plan = fund_plan();
    let model = PreparedModel::prepare(&plan, &VM, target(1)).unwrap();
    let (a, _) = fixture(13);
    let mut b = a.clone();
    b.lot_size.fill(2);
    b.price[7] += 1;
    b.ids[6] = InstanceId(9999);
    let [left, right] = [a, b].map(|p| {
        let mut run = p.start(&model, 2);
        run.activate(Selection::Sparse(&[6, 7])).unwrap();
        run
    });
    let a = project_results(&left, RESULT_VERSION).unwrap();
    let b = project_results(&right, RESULT_VERSION).unwrap();
    assert_eq!(
        a.compare(&b, 0, LOT),
        Err(ComparisonError::DifferentInstance)
    );
    assert_eq!(
        a.compare(&b, 1, LOT),
        Err(ComparisonError::OtherChange(fund::PRICE))
    );
    assert_eq!(
        a.compare(&a, 0, LOT),
        Err(ComparisonError::UnchangedPremise(LOT))
    );
}
