#[path = "../examples/rebalance/fund.rs"]
mod fund;
#[path = "../examples/rebalance/mandate.rs"]
mod mandate;
#[path = "../examples/rebalance/research.rs"]
mod research;
#[path = "../examples/rebalance/threshold.rs"]
mod threshold;

#[path = "../examples/rebalance/population.rs"]
mod population;

use millrace::{
    AssumptionId, AssumptionRef, BytecodeBackend, ColumnData, ColumnId, Diagnostic,
    DiagnosticOutcome, ExperimentDesign, ExperimentError, InputId, Observable, PairError,
    PreparedModel, RootId, ScalarValue, Target, analyze_supports, compile_outputs,
    derive_threshold, validate_experiment, validate_outputs,
};

fn reference(input: InputId) -> AssumptionRef {
    AssumptionRef {
        id: AssumptionId(input.0),
        revision: 1,
    }
}
fn design() -> ExperimentDesign<'static> {
    ExperimentDesign {
        change: reference(fund::LOT_SIZE),
        replacement: ScalarValue::Integer(2),
        target: Observable::Value(fund::OUTPUTS[0]),
        held_fixed: &[],
    }
}

#[test]
fn reject_conflicting_instructions_stale_pins_invalid_replacements_and_unknown_targets() {
    let model = research::build().unwrap();
    let plan = compile_outputs(model.as_ir(), &fund::OUTPUTS).unwrap();
    let err = |d| validate_experiment(&plan, d).err().unwrap();
    let d = design();
    let same = [d.change];
    let e = err(ExperimentDesign {
        held_fixed: &same,
        ..d
    });
    assert_eq!(e.code().id(), "MR-C008");
    assert_eq!(e, ExperimentError::ConflictingInstructions(d.change));
    let stale = AssumptionRef {
        revision: 2,
        ..reference(fund::PRICE)
    };
    let missing = [stale];
    assert_eq!(
        err(ExperimentDesign {
            held_fixed: &missing,
            ..d
        }),
        ExperimentError::UnknownRevision(stale)
    );
    assert!(matches!(
        err(ExperimentDesign {
            replacement: ScalarValue::Integer(0),
            ..d
        }),
        ExperimentError::InvalidReplacement(_)
    ));
    assert!(matches!(
        err(ExperimentDesign {
            target: Observable::Value(RootId(500)),
            ..d
        }),
        ExperimentError::UnknownTarget(_)
    ));
}

#[test]
fn warning_is_structural_pairs_preserve_the_background_and_separate_shares_from_lots() {
    let model = research::build().unwrap();
    let q = threshold::query();
    let fixed = threshold::background(10_000_000, 2500);
    let selection = validate_outputs(model.as_ir(), &[q.root]).unwrap();
    let report = analyze_supports(
        derive_threshold(&selection, q, &fixed, 128).unwrap(),
        research::domain(&[1, 2]),
        research::BUDGET,
    )
    .unwrap();
    let plan = compile_outputs(model.as_ir(), &fund::OUTPUTS).unwrap();
    let vm = BytecodeBackend {
        instruction_limit: 1024,
    };
    let prepared = PreparedModel::prepare(
        &plan,
        &vm,
        Target {
            max_lanes: 1.try_into().unwrap(),
        },
    )
    .unwrap();
    let [adjustment, lots, shares] = fund::OUTPUTS.map(Observable::Value);
    let data = population::read(include_str!("../../../docs/fixtures/rebalance.csv")).unwrap();
    let row = |name| data.labels.iter().position(|&s| s == name).unwrap();
    let pair = |design: ExperimentDesign<'static>| {
        let checked = validate_experiment(&plan, design).unwrap();
        assert_eq!(checked.background().count(), 8);
        checked
            .start(
                &prepared,
                &report,
                data.instances.clone(),
                data.columns.clone(),
            )
            .unwrap()
    };
    let mut warned = pair(design());
    let a = warned.run(row("open")).unwrap();
    assert_eq!(a.warning.unwrap().code().id(), "MR-W001");
    assert_eq!(a.warning.unwrap().outcome(), DiagnosticOutcome::Warning);
    assert_eq!(
        a.comparison.observe(adjustment).unwrap(),
        [ScalarValue::Ratio {
            numerator: 4800,
            denominator: 1
        }; 2]
    );
    assert_eq!(a.comparison.first_effect, Some(fund::COST));
    assert_eq!(
        a.comparison.observe(lots).unwrap(),
        [ScalarValue::Integer(1), ScalarValue::Integer(0)]
    );
    let mut tested = pair(ExperimentDesign {
        target: lots,
        ..design()
    });
    let mut output = Vec::new();
    let scope = millrace::ResearchScope {
        audience: millrace::Audience::Participant,
        model_revision: 1,
        experiment: 1,
    };
    assert_eq!(
        a.record()
            .write_json(scope, &mut output)
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::PermissionDenied
    );
    assert!(output.is_empty());
    let scope = millrace::ResearchScope {
        audience: millrace::Audience::PrivilegedResearch,
        ..scope
    };
    a.record().write_json(scope, &mut output).unwrap();
    let mut again = Vec::new();
    a.record().write_json(scope, &mut again).unwrap();
    assert_eq!(output, again);
    assert!(a.record().write_json(scope, &mut [0u8; 8][..]).is_err());
    let b = tested.run(row("open")).unwrap();
    assert!(b.warning.is_none());
    assert_eq!(a.comparison, b.comparison);
    let closed = tested.run(row("closed")).unwrap();
    assert!(closed.warning.is_none());
    assert_eq!(
        closed.comparison.observe(lots).unwrap(),
        [ScalarValue::Integer(0); 2]
    );
    let c = tested.run(row("two_lots")).unwrap();
    assert_eq!(
        c.comparison.observe(lots).unwrap(),
        [ScalarValue::Integer(2), ScalarValue::Integer(1)]
    );
    assert_eq!(
        c.comparison.observe(shares).unwrap(),
        [ScalarValue::Integer(2); 2]
    );
    assert_eq!(
        c.cases.map(|x| report.region(x).unwrap().prediction),
        [true, true]
    );
    let mut venue = pair(ExperimentDesign {
        target: lots,
        change: reference(fund::OPEN),
        replacement: ScalarValue::Boolean(false),
        ..design()
    });
    let d = venue.run(row("open")).unwrap();
    assert_eq!(d.comparison.first_effect, Some(fund::LOTS));
    assert_eq!(
        d.cases.map(|x| report.region(x).unwrap().prediction),
        [true, false]
    );
    assert!(matches!(
        tested.run(row("negative")),
        Err(PairError::OutsideDomain(_))
    ));
    assert_eq!(tested.run(row("open")).unwrap().cases, a.cases);
    // A requirement failure in only one arm must never return a half-pair.
    let mut invalid = pair(ExperimentDesign {
        change: reference(fund::RETURN_A),
        replacement: ScalarValue::Integer(-1),
        ..design()
    });
    for _ in 0..2 {
        assert!(
            matches!(invalid.run(row("open")),Err(PairError::Activation(millrace::ActivationError::Evaluation(millrace::EvalError::Requirement{reference:r,..}))) if r.id==mandate::RETURN)
        );
    }
    let mut altered = data.columns.clone();
    let (_, ColumnData::Integer(wealth)) = &mut altered[0] else {
        panic!()
    };
    wealth[row("open")] += 1;
    let mut bad = validate_experiment(&plan, design())
        .unwrap()
        .start(&prepared, &report, data.instances.clone(), altered)
        .unwrap();
    assert!(matches!(
        bad.run(row("open")),
        Err(PairError::Background(ColumnId(1)))
    ));
}

#[test]
fn unchanged_numbers_do_not_authorise_a_different_source_or_revision() {
    use millrace::{BindingSource, InputAccess, InputBinding, InputIr, QuantityType, Unit};
    let model = research::build().unwrap();
    let q = threshold::query();
    let fixed = threshold::background(10_000_000, 2500);
    let selection = validate_outputs(model.as_ir(), &[q.root]).unwrap();
    let report = analyze_supports(
        derive_threshold(&selection, q, &fixed, 128).unwrap(),
        research::domain(&[1, 2]),
        research::BUDGET,
    )
    .unwrap();
    let vm = BytecodeBackend {
        instruction_limit: 1024,
    };
    for (column, revision) in [(ColumnId(6), 2), (ColumnId(60), 1)] {
        let mut alternate = fund::build_with_lot(BindingSource::Column(column), revision).unwrap();
        mandate::attach(&mut alternate, false).unwrap();
        let other = compile_outputs(alternate.as_ir(), &fund::OUTPUTS).unwrap();
        let prepared = PreparedModel::prepare(
            &other,
            &vm,
            Target {
                max_lanes: 1.try_into().unwrap(),
            },
        )
        .unwrap();
        let checked = validate_experiment(
            &other,
            ExperimentDesign {
                change: AssumptionRef {
                    revision,
                    ..reference(fund::LOT_SIZE)
                },
                ..design()
            },
        )
        .unwrap();
        let mut data =
            population::read(include_str!("../../../docs/fixtures/rebalance.csv")).unwrap();
        data.columns
            .iter_mut()
            .find(|c| c.0 == ColumnId(6))
            .unwrap()
            .0 = column;
        assert!(matches!(
            checked.start(&prepared, &report, data.instances, data.columns),
            Err(PairError::PlanMismatch)
        ));
    }
    let mut restricted = research::build().unwrap().into_ir();
    restricted.inputs.insert(
        fund::PRICE,
        InputIr::Direct(InputBinding {
            source: BindingSource::Column(ColumnId(5)),
            ty: QuantityType::rational(Unit::Price(millrace::Currency::SEK, fund::B)).into(),
            access: InputAccess::Restricted,
        }),
    );
    assert!(matches!(
        validate_outputs(&restricted, &[q.root]),
        Err(millrace::CompileError::InvalidBinding {
            reason: millrace::BindingError::AccessDenied,
            ..
        })
    ));
}
