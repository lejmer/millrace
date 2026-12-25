use super::{VM, backends, cases::fixture, fund, fund_plan, target};
use millrace::{
    AssumptionId, AssumptionRef, ColumnId, Destination, ExpressionId, InstanceId, OperandIr, PreparedModel,
    ProjectionError, RESULT_VERSION, RealisedOperation, ScalarValue, Selection, project_results,
};

fn ratio(numerator: i64, denominator: i64) -> ScalarValue {
    ScalarValue::Ratio { numerator, denominator }
}

#[test]
fn same_adjustment_has_three_distinct_explanations() {
    let plan = fund_plan();
    let mut previous = None;

    for backend in backends() {
        for width in [1, 3, 64] {
            let model = PreparedModel::prepare(&plan, backend, target(width)).unwrap();

            let (p, _) = fixture(13);

            let mut run = p.start(&model, 4);
            let rows = [6, 8, 7, 6];

            run.activate(Selection::Sparse(&rows)).unwrap();

            let view = project_results(&run, RESULT_VERSION).unwrap();
            let decisions = [0, 1, 2, 3].map(|i| view.explain(i).unwrap());

            for (position, d) in decisions.iter().enumerate() {
                let open = position != 2;
                let lots = i64::from(position == 0 || position == 3);

                assert_eq!(
                    (d.version, d.sequence, d.position, d.instance),
                    (1, 1, position, InstanceId(1000 + rows[position] as u64))
                );

                assert_eq!(d.outputs.len(), 3);

                let sources = [fund::ADJUSTMENT, fund::LOTS, fund::SHARES];

                let values = [
                    ratio(4800, 1),
                    ScalarValue::Integer(lots),
                    ScalarValue::Integer(lots),
                ];

                for (i, v) in d.outputs.iter().enumerate() {
                    assert_eq!((v.root, v.expression, v.value), (fund::OUTPUTS[i], sources[i], values[i]));
                }

                let step = |id| d.steps.iter().find(|s| s.expression == id);

                assert_eq!(
                    step(fund::LOTS).unwrap().operation,
                    RealisedOperation::Branch {
                        guard: OperandIr::Input(fund::OPEN),
                        taken: open,
                        selected: OperandIr::Expression(ExpressionId(if open {
                            11
                        } else {
                            12
                        })),
                    }
                );

                assert_eq!(
                    step(fund::COST).map(|s| s.value),
                    open.then_some(ratio(
                        if position == 1 {
                            5000
                        } else {
                            2500
                        },
                        1
                    ))
                );

                assert_eq!(
                    step(ExpressionId(10)).map(|s| s.value),
                    open.then_some(ratio(
                        if position == 1 {
                            24
                        } else {
                            48
                        },
                        25
                    ))
                );

                assert_eq!(step(ExpressionId(12)).is_some(), !open);

                assert_eq!(
                    d.inputs.len(),
                    if open {
                        9
                    } else {
                        8
                    }
                );

                assert_eq!(d.inputs.iter().any(|i| i.input == fund::PRICE), open);

                for input in &d.inputs {
                    assert_eq!(
                        input.assumption,
                        Some(AssumptionRef { id: AssumptionId(input.input.0), revision: 1 })
                    );

                    assert_eq!(input.column.is_some(), input.input.0 <= 7);
                }

                let mut out = Vec::new();

                d.write_json(&mut out).unwrap();

                let json = std::str::from_utf8(&out).unwrap();

                assert!(json.contains(r#""root":"101","expression":"6","domain":"rational","unit":"money","currency":"SEK","value":{"numerator":"4800","denominator":"1"}"#));
                assert_eq!(json.contains(r#""op":"divide""#), open);
                assert_eq!(json.contains(r#""op":"branch","taken":true"#), open);
            }

            if let Some(first) = &previous {
                assert_eq!(first, &decisions);
            }

            previous = Some(decisions);
        }
    }
}

#[test]
fn input_edits_failure_and_reset_cannot_rewrite_the_evidence() {
    let plan = fund_plan();

    for backend in backends() {
        let model = PreparedModel::prepare(&plan, backend, target(1)).unwrap();

        let (p, _) = fixture(13);

        let mut run = p.start(&model, 2);
        let selection = Selection::Sparse(&[6, 8]);

        run.activate(selection).unwrap();

        let first = project_results(&run, 1).unwrap().explain(0).unwrap();

        let Some(Destination::Boolean(open)) = run.input_mut(ColumnId(7)) else {
            panic!()
        };

        open[6] = false;

        let Some(Destination::Integer(price)) = run.input_mut(ColumnId(5)) else {
            panic!()
        };

        price[8] = i64::MAX;
        assert!(run.activate(selection).is_err());
        run.reset_worker();
        assert_eq!(project_results(&run, 1).unwrap().explain(0).unwrap(), first);

        let only = Selection::Dense { start: 6, count: 1 };

        run.activate(only).unwrap();

        let closed = project_results(&run, 1).unwrap().explain(0).unwrap();

        assert_eq!(closed.sequence, 2);
        assert_eq!(closed.outputs[1].value, ScalarValue::Integer(0));
        assert_eq!(first.outputs[1].value, ScalarValue::Integer(1));
        assert_eq!(closed.outputs[0], first.outputs[0]);
    }
}

#[test]
fn empty_selections_and_unsupported_versions_are_explicit() {
    let plan = fund_plan();
    let model = PreparedModel::prepare(&plan, &VM, target(2)).unwrap();

    let (p, _) = fixture(1);

    let mut run = p.start(&model, 1);

    assert_eq!(project_results(&run, 2).err(), Some(ProjectionError::UnsupportedVersion(2)));
    assert_eq!(project_results(&run, 1).err(), Some(ProjectionError::NoCommit));
    run.activate(Selection::Dense { start: usize::MAX, count: 0 }).unwrap();

    let view = project_results(&run, 1).unwrap();

    assert!(view.instances().is_empty());
    assert_eq!(view.explain(0), Err(ProjectionError::UnknownPosition(0)));
}

#[test]
fn closed_guard_omits_overflowing_cost_and_price() {
    let plan = fund_plan();
    let model = PreparedModel::prepare(&plan, &VM, target(2)).unwrap();

    let (mut p, _) = fixture(1);

    p.price[0] = i64::MAX;
    p.lot_size[0] = 2;
    p.open[0] = false;

    let mut run = p.start(&model, 1);

    run.activate(Selection::Dense { start: 0, count: 1 }).unwrap();

    let d = project_results(&run, 1).unwrap().explain(0).unwrap();

    assert!(!d.inputs.iter().any(|i| i.input == fund::PRICE));
    assert!(!d.steps.iter().any(|s| s.expression == fund::COST));
    assert!(d.inputs.iter().any(|i| i.input == fund::LOT_SIZE));
}
