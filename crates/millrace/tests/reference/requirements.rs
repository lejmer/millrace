use super::cases::{Results, fixture};
use super::{backends, fund, mandate, target};
use millrace::{
    ActivationError, AssumptionCategory, AssumptionContentIr, AssumptionId, AssumptionIr,
    AssumptionRef, BinaryOperator, BindingSource, Column, ColumnId, Comparison, CompileError,
    ConstraintError, ConstraintIr, ConstraintRole, ConstraintUseIr, Destination, Diagnostic,
    DiagnosticCode, EvalError, ExpressionId, ExpressionIr, OperandIr, PredicateIr, PreparedModel,
    RESULT_VERSION, Rational, RequirementCondition, ScalarValue, Selection, compile_outputs,
    project_results,
};
use millrace_backend::BatchInputs;

fn ratio(n: i64, d: i64) -> ScalarValue {
    ScalarValue::Ratio {
        numerator: n,
        denominator: d,
    }
}

#[test]
fn fixed_weights_reject_before_lowering_only_under_the_declared_mandate() {
    let compile = |b, revision, leveraged| {
        let mut model = fund::build_with_sources(
            BindingSource::Column(ColumnId(6)),
            1,
            Some((revision, [ratio(80, 100), ratio(b, 100)])),
        )
        .unwrap();
        mandate::attach(&mut model, leveraged).unwrap();
        compile_outputs(model.as_ir(), &fund::OUTPUTS)
    };
    let error = compile(50, 2, false).unwrap_err();
    assert_eq!(error.code().id(), "MR-C005");
    assert_eq!(
        error,
        CompileError::Constraint {
            root: fund::OUTPUTS[0],
            reference: AssumptionRef {
                id: mandate::WEIGHTS,
                revision: 1
            },
            reason: ConstraintError::Violation {
                left: ratio(13, 10),
                op: Comparison::AtMost,
                right: ratio(1, 1)
            }
        }
    );
    let valid = compile(20, 3, false).unwrap();
    assert_eq!(
        valid.requirements()[0].condition,
        RequirementCondition::Proven
    );
    assert!(!valid.steps().iter().any(|s| s.source == ExpressionId(23)));
    assert!(compile(50, 2, true).is_ok());
}

#[test]
fn a_late_bad_row_preserves_the_publication_and_corrected_retry_commits_once() {
    let mut model = fund::build_model().unwrap();
    mandate::attach(&mut model, false).unwrap();
    let plan = compile_outputs(model.as_ir(), &fund::OUTPUTS).unwrap();
    assert_eq!(plan.requirements().len(), 9);
    assert_eq!(
        plan.requirements()
            .iter()
            .filter(|r| matches!(r.condition, RequirementCondition::Check { .. }))
            .count(),
        3
    );
    for backend in backends() {
        let prepared = PreparedModel::prepare(&plan, backend, target(2)).unwrap();
        let (mut p, _) = fixture(6);
        p.a[4] = Rational::new(4, 5).unwrap();
        p.b[4] = Rational::new(1, 5).unwrap();
        let instance = p.ids[4];
        let mut run = p.start(&prepared, 6);
        let select = Selection::Sparse(&[3, 1, 4, 0]);
        run.activate(select).unwrap();
        let snapshot = |run: &millrace::Simulation<'_>| {
            project_results(run, RESULT_VERSION)
                .unwrap()
                .explain(2)
                .unwrap()
        };
        let before = snapshot(&run);
        let set = |run: &mut millrace::Simulation<'_>, n| {
            let Some(Destination::Rational(col)) = run.input_mut(ColumnId(fund::WEIGHT_B.0)) else {
                panic!()
            };
            col[4] = Rational::new(n, 100).unwrap();
        };
        set(&mut run, 50);
        for _ in 0..2 {
            let Some(ActivationError::Evaluation(error)) = run.activate(select).err() else {
                panic!()
            };
            assert_eq!(error.code().id(), "MR-R004");
            assert_eq!(
                error,
                EvalError::Requirement {
                    instance,
                    row: 4,
                    root: fund::OUTPUTS[0],
                    reference: AssumptionRef {
                        id: mandate::WEIGHTS,
                        revision: 1
                    },
                    left: ratio(13, 10),
                    op: Comparison::AtMost,
                    right: ratio(1, 1)
                }
            );
            assert_eq!(run.latest().unwrap().sequence(), 1);
            assert_eq!(snapshot(&run), before);
        }
        set(&mut run, 20);
        assert_eq!(run.activate(select).unwrap().sequence(), 2);
        let Some(Column::Rational(values)) =
            run.latest().unwrap().input(ColumnId(fund::WEIGHT_B.0))
        else {
            panic!()
        };
        assert_eq!(values[2], Rational::new(1, 5).unwrap());
    }
}

#[test]
fn mandate_domains_apply_to_selected_rows_and_first_failure_follows_lane_order() {
    let mut m = fund::build_model().unwrap();
    mandate::attach(&mut m, false).unwrap();
    let plan = compile_outputs(m.as_ir(), &fund::OUTPUTS).unwrap();
    let (mut p, expected) = fixture(131);
    p.wealth[1] = 0;
    p.wealth[2] = -1;
    p.returns[65] = (-1).into();
    p.returns[66] = Rational::new(-11, 10).unwrap();
    p.b[99] = 1.into();
    for backend in backends() {
        let program = backend.prepare(&plan, target(131)).unwrap();
        let mut worker = program.create_worker();
        let columns = p.columns(&plan);
        let mut out = Results::new(131);
        let valid = Selection::Sparse(&[0, 7, 130]);
        let batch = |selection| BatchInputs {
            instances: &p.ids,
            columns: &columns,
            selection,
        };
        out.evaluate(&mut *worker, batch(valid)).unwrap();
        out.check(&expected, valid);
        let previous = out.clone();
        for (row, id) in [
            (1, mandate::WEALTH),
            (2, mandate::WEALTH),
            (65, mandate::RETURN),
            (66, mandate::RETURN),
            (99, mandate::WEIGHTS),
        ] {
            let rows = [0, row, 99];
            let failure = out
                .evaluate(
                    &mut *worker,
                    BatchInputs {
                        instances: &p.ids,
                        columns: &columns,
                        selection: Selection::Sparse(&rows),
                    },
                )
                .unwrap_err();
            assert!(
                matches!(failure,EvalError::Requirement{row:r,reference,..} if r==row && reference.id==id)
            );
            assert_eq!(out, previous);
        }
    }
}

#[test]
fn a_dynamic_guard_masks_undefined_arithmetic_across_mask_words() {
    use OperandIr::{Expression, Input};
    let mut m = fund::build_model().unwrap();
    let division = ExpressionId(80);
    m.define_expression(
        division,
        ExpressionIr::binary(
            BinaryOperator::Divide,
            Input(fund::WEIGHT_A),
            Input(fund::RETURN_A),
        ),
    )
    .unwrap();
    require(
        &mut m,
        Some(Input(fund::OPEN)),
        PredicateIr::Compare {
            left: Expression(division),
            op: Comparison::Greater,
            right: Input(fund::WEIGHT_A),
        },
    );
    let plan = compile_outputs(m.as_ir(), &fund::OUTPUTS).unwrap();
    for backend in backends() {
        let program = backend.prepare(&plan, target(130)).unwrap();
        let mut worker = program.create_worker();
        let (mut p, _) = fixture(130);
        p.open.fill(false);
        p.returns.fill(0.into());
        p.open[64] = true;
        p.returns[64] = Rational::new(1, 2).unwrap();
        let mut out = Results::new(130);
        let mut run = |p: &super::cases::Population| {
            out.evaluate(
                &mut *worker,
                BatchInputs {
                    instances: &p.ids,
                    columns: &p.columns(&plan),
                    selection: Selection::Dense {
                        start: 0,
                        count: 130,
                    },
                },
            )
        };
        run(&p).unwrap();
        p.open[129] = true;
        assert!(
            matches!(run(&p),Err(EvalError::Arithmetic{instance,expression,..}) if instance==p.ids[129] && expression==division)
        );
        p.returns[64] = 1.into();
        let failure = run(&p).unwrap_err();
        assert_eq!(failure.code(), DiagnosticCode::RuntimeRequirementViolated);
        assert!(matches!(failure, EvalError::Requirement { row: 64, .. }));
        p.open.fill(false);
        run(&p).unwrap();
    }
}

fn require(m: &mut millrace::ModelBuilder, guard: Option<OperandIr>, predicate: PredicateIr) {
    let reference = AssumptionRef {
        id: AssumptionId(90),
        revision: 1,
    };
    m.declare_assumption(AssumptionIr {
        reference,
        name: "test requirement".into(),
        category: AssumptionCategory::Scenario,
        statement: "decision precondition".into(),
        scope: "fund".into(),
        origin: file!().into(),
        rationale: "test masked errors".into(),
        content: AssumptionContentIr::Constraint(ConstraintIr { guard, predicate }),
    })
    .unwrap();
    m.attach_constraint(ConstraintUseIr {
        root: fund::OUTPUTS[0],
        reference,
        role: ConstraintRole::Required,
    })
    .unwrap();
}

#[test]
fn boolean_truth_and_integer_comparisons_report_exact_operands() {
    use OperandIr::Input;
    use millrace::{InputAccess, InputBinding, InputId, InputIr, QuantityType, Unit};
    let one = InputId(50);
    for (predicate, left, right) in [
        (
            PredicateIr::Holds(Input(fund::OPEN)),
            ScalarValue::Boolean(false),
            ScalarValue::Boolean(true),
        ),
        (
            PredicateIr::Compare {
                left: Input(fund::LOT_SIZE),
                op: Comparison::Equal,
                right: Input(one),
            },
            ScalarValue::Integer(2),
            ScalarValue::Integer(1),
        ),
    ] {
        let mut m = fund::build_model().unwrap();
        m.declare_input(
            one,
            InputIr::Direct(InputBinding {
                ty: QuantityType::integer(Unit::SharesPerLot(fund::B)).into(),
                source: BindingSource::Fixed(ScalarValue::Integer(1)),
                access: InputAccess::Readable,
            }),
        )
        .unwrap();
        require(&mut m, None, predicate);
        let plan = compile_outputs(m.as_ir(), &fund::OUTPUTS).unwrap();
        for backend in backends() {
            let prepared = PreparedModel::prepare(&plan, backend, target(64)).unwrap();
            let (mut p, _) = fixture(2);
            p.open = vec![true, false];
            p.lot_size = vec![1, 2];
            let mut run = p.start(&prepared, 2);
            run.activate(Selection::Sparse(&[0])).unwrap();
            let failure = run.activate(Selection::Sparse(&[1])).err().unwrap();
            assert!(
                matches!(failure,ActivationError::Evaluation(EvalError::Requirement{left:a,right:b,row:1,..}) if (a,b)==(left,right)),
                "{failure:?}"
            );
        }
    }
}
