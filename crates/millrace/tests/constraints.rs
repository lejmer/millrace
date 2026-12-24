#[path = "../examples/rebalance/fund.rs"]
mod fund;

use millrace::{
    Applicability, AssumptionCategory, AssumptionContentIr, AssumptionId, AssumptionIr,
    AssumptionRef, BinaryOperator, BindingError, BindingSource, ColumnId, Comparison, CompileError,
    ConstraintError, ConstraintIr, ConstraintRole, ConstraintUseIr, Diagnostic, DiagnosticCode,
    DiagnosticOutcome, EvalError, ExpressionId, ExpressionIr, InputAccess, InputBinding,
    InputDomainError, InputId, InputIr, InputSite, InstanceId, ModelBuilder, ModelIr, OperandIr,
    PredicateIr, PremiseError, QuantityType, RootId, ScalarValue, Unit, ValueType,
    analyze_constraints, compile_output, compile_outputs,
};

const ROOT: RootId = fund::OUTPUTS[1];
const ALIAS: RootId = RootId(404);
const REF: AssumptionRef = AssumptionRef {
    id: AssumptionId(100),
    revision: 3,
};
const OPEN: OperandIr = OperandIr::Input(fund::OPEN);
const LOT: OperandIr = OperandIr::Input(fund::LOT_SIZE);
const ONE: InputId = InputId(50);

fn usage(root: RootId, role: ConstraintRole) -> ConstraintUseIr {
    ConstraintUseIr {
        root,
        role,
        reference: REF,
    }
}

fn premise(guard: Option<OperandIr>, predicate: PredicateIr) -> AssumptionIr {
    AssumptionIr {
        reference: REF,
        name: "venue.B.one_share".into(),
        category: AssumptionCategory::InstitutionalRule,
        statement: "one share per lot".into(),
        scope: "fund".into(),
        origin: file!().into(),
        rationale: "compare lot rules".into(),
        content: AssumptionContentIr::Constraint(ConstraintIr { guard, predicate }),
    }
}

fn one_share() -> PredicateIr {
    PredicateIr::Compare {
        left: LOT,
        op: Comparison::Equal,
        right: OperandIr::Input(ONE),
    }
}

fn model() -> ModelBuilder {
    let mut m = fund::build_with_lot(BindingSource::Fixed(ScalarValue::Integer(2)), 7).unwrap();
    m.declare_input(
        ONE,
        InputIr::Direct(InputBinding {
            ty: QuantityType::integer(Unit::SharesPerLot(fund::B)).into(),
            source: BindingSource::Fixed(ScalarValue::Integer(1)),
            access: InputAccess::Readable,
        }),
    )
    .unwrap();
    m.declare_output(ALIAS, fund::LOTS).unwrap();
    m
}

fn failure(m: &ModelIr) -> CompileError {
    analyze_constraints(m, &[ROOT])
        .err()
        .expect("invalid constraint")
}

#[test]
fn same_definition_different_roles_and_no_candidate_columns_in_execution() {
    let mut m = model();
    let plan = compile_output(m.as_ir(), ROOT).unwrap();
    m.declare_assumption(premise(Some(OPEN), one_share()))
        .unwrap();
    m.attach_constraint(usage(ALIAS, ConstraintRole::Required))
        .unwrap();
    m.attach_constraint(usage(ROOT, ConstraintRole::Candidate))
        .unwrap();
    assert!(
        m.attach_constraint(usage(ALIAS, ConstraintRole::Candidate))
            .is_err()
    );
    let typed = analyze_constraints(m.as_ir(), &[ALIAS, ROOT]).unwrap();
    assert_eq!(typed.constraints().len(), 2);
    assert_eq!(
        typed.constraints()[0].usage,
        usage(ALIAS, ConstraintRole::Required)
    );
    assert_eq!(
        typed.constraints()[1].usage,
        usage(ROOT, ConstraintRole::Candidate)
    );
    assert!(std::ptr::eq(
        typed.constraints()[0].declaration,
        typed.constraints()[1].declaration
    ));
    assert_eq!(typed.applicability(0), Some(Applicability::Guarded(OPEN)));
    assert_eq!(typed.applicability(2), None);
    let slot = typed.dependencies().input_index(fund::LOT_SIZE).unwrap();
    assert_eq!(
        typed.resolved_inputs()[slot].assumption.unwrap().revision,
        7
    );
    assert!(typed.dependencies().input_index(ONE).is_some());
    assert_eq!(compile_output(m.as_ir(), ROOT).unwrap(), plan);
    let joint = compile_outputs(m.as_ir(), &[ROOT, ALIAS]).unwrap();
    assert_eq!(joint.requirements().len(), 1);
    assert_eq!(joint.requirements()[0].output, 1);
    assert!(matches!(
        joint.requirements()[0].condition,
        millrace::RequirementCondition::Check { guard: Some(_), .. }
    ));
}

#[test]
fn a_fixed_guard_resolves_independently_of_the_predicate() {
    for active in [true, false] {
        let mut m = model();
        let id = InputId(52);
        m.declare_input(
            id,
            InputIr::Direct(InputBinding {
                ty: ValueType::Boolean,
                source: BindingSource::Fixed(ScalarValue::Boolean(active)),
                access: InputAccess::Readable,
            }),
        )
        .unwrap();
        m.declare_assumption(premise(Some(OperandIr::Input(id)), one_share()))
            .unwrap();
        let plan = compile_output(m.as_ir(), ROOT).unwrap();
        m.attach_constraint(usage(ROOT, ConstraintRole::RequiredStatic))
            .unwrap();
        let selection = analyze_constraints(m.as_ir(), &[ROOT]).unwrap();
        if active {
            assert_eq!(selection.applicability(0), Some(Applicability::Active));
            assert_eq!(
                compile_output(m.as_ir(), ROOT).unwrap_err().code(),
                DiagnosticCode::RequirementViolated
            );
        } else {
            assert_eq!(selection.applicability(0), Some(Applicability::Inactive));
            let inactive = compile_output(m.as_ir(), ROOT).unwrap();
            assert_eq!(inactive.inputs(), plan.inputs());
            assert_eq!(inactive.steps(), plan.steps());
            assert_eq!(
                inactive.requirements()[0].condition,
                millrace::RequirementCondition::Inactive
            );
        }
    }
}

#[test]
fn a_constraint_can_reach_an_extra_expression_without_changing_the_root() {
    let mut m = fund::build_model().unwrap();
    let sum = ExpressionId(70);
    let one = ExpressionId(71);
    m.define_expression(
        sum,
        ExpressionIr::binary(
            BinaryOperator::Add,
            OperandIr::Input(fund::WEIGHT_A),
            OperandIr::Input(fund::WEIGHT_B),
        ),
    )
    .unwrap();
    m.define_expression(one, ExpressionIr::One).unwrap();
    m.declare_assumption(premise(
        None,
        PredicateIr::Compare {
            left: OperandIr::Expression(sum),
            op: Comparison::AtMost,
            right: OperandIr::Expression(one),
        },
    ))
    .unwrap();
    m.attach_constraint(usage(ROOT, ConstraintRole::Candidate))
        .unwrap();
    let typed = analyze_constraints(m.as_ir(), &[ROOT]).unwrap();
    assert_eq!(typed.dependencies().roots(), &[(ROOT, fund::LOTS)]);
    assert_eq!(
        typed.operand_type(OperandIr::Expression(sum)),
        Some(QuantityType::rational(Unit::Scalar).into())
    );
    assert_eq!(typed.applicability(0), Some(Applicability::Active));
    assert_eq!(typed.dependencies().definitions().len(), 19);
    assert_eq!(typed.resolved_inputs().len(), 9);
    assert_eq!(compile_output(m.as_ir(), ROOT).unwrap().steps().len(), 17);
    let mut m = m.into_ir();
    m.expressions
        .insert(sum, ExpressionIr::Floor(OperandIr::Expression(sum)));
    assert_eq!(failure(&m), CompileError::Cycle(sum));
    assert!(compile_output(&m, ROOT).is_ok());
}

#[test]
fn builder_and_direct_ir_reject_the_same_bad_types_before_lowering() {
    for (guard, predicate) in [
        (Some(LOT), one_share()),
        (None, PredicateIr::Holds(LOT)),
        (
            None,
            PredicateIr::Compare {
                left: LOT,
                op: Comparison::Equal,
                right: OperandIr::Input(fund::PRICE),
            },
        ),
        (
            None,
            PredicateIr::Compare {
                left: OPEN,
                op: Comparison::AtLeast,
                right: OPEN,
            },
        ),
    ] {
        let mut built = model();
        let mut direct = model().into_ir();
        let use_ir = usage(ROOT, ConstraintRole::Required);
        built.attach_constraint(use_ir).unwrap();
        direct.constraints.insert(use_ir).unwrap();
        built.declare_assumption(premise(guard, predicate)).unwrap();
        direct
            .assumptions
            .insert(premise(guard, predicate))
            .unwrap();
        let error = failure(&direct);
        assert_eq!(error.code(), DiagnosticCode::InvalidConstraint);
        assert_eq!(error, failure(built.as_ir()));
        assert_eq!(compile_output(&direct, ROOT).unwrap_err(), error);
        assert!(
            analyze_constraints(&direct, &[ALIAS])
                .unwrap()
                .constraints()
                .is_empty()
        );
    }
}

#[test]
fn missing_stale_and_wrong_kind_are_distinct_for_both_paths() {
    let mut m = model();
    let mut link = usage(ROOT, ConstraintRole::Required);
    link.reference.revision = 2;
    m.attach_constraint(link).unwrap();
    let expected = |reason| CompileError::Constraint {
        root: ROOT,
        reference: link.reference,
        reason: ConstraintError::Premise(reason),
    };
    assert_eq!(failure(m.as_ir()), expected(PremiseError::Missing));
    m.declare_assumption(premise(None, one_share())).unwrap();
    assert_eq!(
        failure(m.as_ir()),
        expected(PremiseError::Stale { available: 3 })
    );
    let mut m = model().into_ir();
    let InputIr::Assumption(reference) = m.inputs[&fund::LOT_SIZE] else {
        panic!()
    };
    m.constraints
        .insert(ConstraintUseIr { reference, ..link })
        .unwrap();
    assert!(matches!(
        failure(&m),
        CompileError::Constraint {
            reason: ConstraintError::Premise(PremiseError::ExpectedConstraint),
            ..
        }
    ));
    m.assumptions.insert(premise(None, one_share())).unwrap();
    for (p, reason) in [
        (REF, PremiseError::ExpectedBinding),
        (
            AssumptionRef {
                revision: 6,
                ..reference
            },
            PremiseError::Stale { available: 7 },
        ),
    ] {
        m.inputs.insert(fund::LOT_SIZE, InputIr::Assumption(p));
        assert!(matches!(
            compile_output(&m, ALIAS),
            Err(CompileError::InvalidPremise {reference, reason:r, ..}) if reference == p && r == reason
        ));
    }
}

#[test]
fn direct_constraint_reads_have_real_use_sites_and_obey_access_and_column_checks() {
    let mut m = model().into_ir();
    let id = InputId(90);
    m.constraints
        .insert(usage(ROOT, ConstraintRole::Candidate))
        .unwrap();
    m.assumptions
        .insert(premise(None, PredicateIr::Holds(OperandIr::Input(id))))
        .unwrap();
    let site = InputSite::Constraint(REF);
    assert_eq!(
        failure(&m),
        CompileError::UnboundInput {
            root: ROOT,
            input: id,
            site
        }
    );
    let binding = InputBinding::column(ColumnId(fund::PRICE.0), ValueType::Boolean);
    m.inputs.insert(
        id,
        InputIr::Direct(InputBinding {
            access: InputAccess::Restricted,
            ..binding
        }),
    );
    assert_eq!(
        failure(&m),
        CompileError::InvalidBinding {
            root: ROOT,
            site,
            input: id,
            assumption: None,
            reason: BindingError::AccessDenied
        }
    );
    m.inputs.insert(id, InputIr::Direct(binding));
    assert!(matches!(
        failure(&m),
        CompileError::ConflictingColumn { second, .. } if second == id
    ));
    m.inputs.insert(
        id,
        InputIr::Direct(InputBinding::column(ColumnId(90), ValueType::Boolean)),
    );
    assert!(analyze_constraints(&m, &[ROOT]).is_ok());
    assert_eq!(compile_output(&m, ROOT).unwrap().inputs().len(), 9);
}

#[test]
fn diagnostic_consequences_are_independent_of_presentation() {
    let error = EvalError::InvalidInput {
        instance: InstanceId(1),
        input: fund::LOT_SIZE,
        reason: InputDomainError::InvalidLotSize,
    };
    assert_eq!(error.outcome(), DiagnosticOutcome::RuntimeError);
    assert_eq!(error.code().id(), "MR-R002");
    let warning = DiagnosticCode::NoDependencyPath;
    assert_eq!(warning.outcome(), DiagnosticOutcome::Warning);
    assert_eq!(warning.id(), "MR-W001");
}

#[test]
fn guarded_uses_preserve_the_expression_and_all_overlapping_requirements() {
    let mut m = model();
    let guard = ExpressionId(120);
    m.define_expression(
        guard,
        ExpressionIr::binary(BinaryOperator::Greater, LOT, OperandIr::Input(ONE)),
    )
    .unwrap();
    let guard = OperandIr::Expression(guard);
    for id in [u64::MAX, 0] {
        let reference = AssumptionRef {
            id: AssumptionId(id),
            revision: 1,
        };
        m.declare_assumption(AssumptionIr {
            reference,
            ..premise(Some(guard), one_share())
        })
        .unwrap();
        m.attach_constraint(ConstraintUseIr {
            reference,
            ..usage(ROOT, ConstraintRole::Required)
        })
        .unwrap();
    }
    let typed = analyze_constraints(m.as_ir(), &[ROOT]).unwrap();
    assert_eq!(typed.constraints().len(), 2);
    assert_eq!(typed.constraints()[0].usage.reference.id, AssumptionId(0));
    assert_eq!(
        typed.constraints()[1].usage.reference.id,
        AssumptionId(u64::MAX)
    );
    assert_eq!(typed.applicability(0), Some(Applicability::Guarded(guard)));
    assert_eq!(typed.operand_type(guard), Some(ValueType::Boolean));
    assert_eq!(typed.dependencies().definitions().len(), 18);
    assert_eq!(
        compile_output(m.as_ir(), ROOT).unwrap_err().code(),
        DiagnosticCode::RequirementViolated
    );
}

#[test]
fn a_stale_candidate_blocks_only_the_query_that_uses_it() {
    let candidate = |revision| {
        let mut m = model();
        m.declare_assumption(premise(None, PredicateIr::Holds(OPEN)))
            .unwrap();
        m.attach_constraint(ConstraintUseIr {
            reference: AssumptionRef { revision, ..REF },
            ..usage(ROOT, ConstraintRole::Candidate)
        })
        .unwrap();
        m
    };
    let stale = candidate(1);
    let error = failure(stale.as_ir());
    assert_eq!(error.code().id(), "MR-C002");
    assert!(matches!(
        error,
        CompileError::Constraint {
            reference: AssumptionRef { revision: 1, .. },
            reason: ConstraintError::Premise(PremiseError::Stale { available: 3 }),
            ..
        }
    ));
    assert!(analyze_constraints(stale.as_ir(), &[ALIAS]).is_ok());
    let corrected = candidate(REF.revision);
    assert_eq!(
        analyze_constraints(corrected.as_ir(), &[ROOT])
            .unwrap()
            .constraints()[0]
            .usage
            .reference,
        REF
    );
    assert_eq!(
        compile_output(stale.as_ir(), ROOT).unwrap(),
        compile_output(corrected.as_ir(), ROOT).unwrap()
    );
}

#[test]
fn required_one_share_is_an_error_but_a_candidate_leaves_two_shares_available() {
    let mut m = model();
    m.declare_assumption(premise(None, one_share())).unwrap();
    m.attach_constraint(usage(ROOT, ConstraintRole::Required))
        .unwrap();
    m.attach_constraint(usage(ALIAS, ConstraintRole::Candidate))
        .unwrap();
    assert_eq!(
        compile_output(m.as_ir(), ROOT).unwrap_err(),
        CompileError::Constraint {
            root: ROOT,
            reference: REF,
            reason: ConstraintError::Violation {
                left: ScalarValue::Integer(2),
                op: Comparison::Equal,
                right: ScalarValue::Integer(1)
            }
        }
    );
    let plan = compile_output(m.as_ir(), ALIAS).unwrap();
    assert!(plan.requirements().is_empty());
    assert_eq!(
        plan.inputs()
            .iter()
            .find(|x| x.id == fund::LOT_SIZE)
            .unwrap()
            .binding
            .source,
        BindingSource::Fixed(ScalarValue::Integer(2))
    );
}

#[test]
fn static_only_unknown_is_distinct_from_domain_proof_and_contradiction() {
    let build = |op| {
        let mut m = model().into_ir();
        m.inputs.insert(
            fund::LOT_SIZE,
            InputIr::Direct(InputBinding::column(
                ColumnId(6),
                QuantityType::integer(Unit::SharesPerLot(fund::B)),
            )),
        );
        m.assumptions
            .insert(premise(
                None,
                PredicateIr::Compare {
                    left: LOT,
                    op,
                    right: OperandIr::Input(ONE),
                },
            ))
            .unwrap();
        m.constraints
            .insert(usage(ROOT, ConstraintRole::RequiredStatic))
            .unwrap();
        compile_output(&m, ROOT)
    };
    let proven = build(Comparison::AtLeast).unwrap();
    assert_eq!(
        proven.requirements()[0].condition,
        millrace::RequirementCondition::Proven
    );
    assert!(!proven.inputs().iter().any(|x| x.id == ONE));
    assert_eq!(
        build(Comparison::Equal).unwrap_err().code(),
        DiagnosticCode::UnprovenRequirement
    );
    assert_eq!(
        build(Comparison::Less).unwrap_err().code(),
        DiagnosticCode::RequirementViolated
    );
}

#[test]
fn discharged_column_bound_still_rejects_an_invalid_lot_on_an_unrelated_output() {
    let mut m = model().into_ir();
    let root = fund::OUTPUTS[0];
    m.inputs.insert(
        fund::LOT_SIZE,
        InputIr::Direct(InputBinding::column(
            ColumnId(6),
            QuantityType::integer(Unit::SharesPerLot(fund::B)),
        )),
    );
    m.assumptions
        .insert(premise(
            None,
            PredicateIr::Compare {
                left: LOT,
                op: Comparison::AtLeast,
                right: OperandIr::Input(ONE),
            },
        ))
        .unwrap();
    m.constraints
        .insert(usage(root, ConstraintRole::RequiredStatic))
        .unwrap();
    let plan = compile_output(&m, root).unwrap();
    assert_eq!(
        plan.requirements()[0].condition,
        millrace::RequirementCondition::Proven
    );
    let check = |lot| {
        plan.validate_instance(|id| {
            Some(ScalarValue::Integer(if id == ColumnId(6) {
                lot
            } else {
                1
            }))
        })
    };
    check(1).unwrap();
    assert!(check(0).is_err());
}

#[test]
fn a_known_zero_divisor_is_only_a_compile_error_if_demanded() {
    use OperandIr::{Expression, Input};
    let zero = ExpressionId(90);
    let division = ExpressionId(91);
    let never = ExpressionId(92);
    let build = |guard| {
        let mut m = model();
        m.define_expression(
            zero,
            ExpressionIr::Zero(QuantityType::rational(Unit::Scalar)),
        )
        .unwrap();
        m.define_expression(
            division,
            ExpressionIr::binary(
                BinaryOperator::Divide,
                Input(fund::WEIGHT_A),
                Expression(zero),
            ),
        )
        .unwrap();
        m.define_expression(
            never,
            ExpressionIr::binary(BinaryOperator::Greater, Expression(zero), Expression(zero)),
        )
        .unwrap();
        m.declare_assumption(premise(
            guard,
            PredicateIr::Compare {
                left: Expression(division),
                op: Comparison::AtLeast,
                right: Expression(zero),
            },
        ))
        .unwrap();
        m.attach_constraint(usage(ROOT, ConstraintRole::Required))
            .unwrap();
        compile_output(m.as_ir(), ROOT)
    };
    let error = build(None).unwrap_err();
    assert_eq!(error.code().id(), "MR-C006");
    assert!(
        matches!(error,CompileError::Constraint{reason:ConstraintError::Undefined{expression,..},..} if expression==division)
    );
    let inactive = build(Some(Expression(never))).unwrap();
    assert_eq!(
        inactive.requirements()[0].condition,
        millrace::RequirementCondition::Inactive
    );
    assert!(!inactive.steps().iter().any(|s| s.source == division));
    assert!(matches!(
        build(Some(OPEN)).unwrap().requirements()[0].condition,
        millrace::RequirementCondition::Check { guard: Some(_), .. }
    ));
}

#[test]
fn joint_bounds_name_both_uses_and_respect_strictness_and_scope() {
    let build = |op, guard| {
        let mut m = fund::build_model().unwrap();
        let value = OperandIr::Input(fund::RETURN_A);
        let id = ExpressionId(100);
        m.define_expression(id, ExpressionIr::One).unwrap();
        for (i, root, test) in [(0, ROOT, Comparison::AtLeast), (1, fund::OUTPUTS[0], op)] {
            let reference = AssumptionRef {
                id: AssumptionId(120 + i),
                revision: 3,
            };
            let mut decl = premise(
                if i == 1 { guard } else { None },
                PredicateIr::Compare {
                    left: value,
                    op: test,
                    right: OperandIr::Expression(id),
                },
            );
            decl.reference = reference;
            m.declare_assumption(decl).unwrap();
            m.attach_constraint(ConstraintUseIr {
                root,
                reference,
                role: ConstraintRole::Required,
            })
            .unwrap();
            compile_output(m.as_ir(), root).unwrap();
        }
        compile_outputs(m.as_ir(), &[ROOT, fund::OUTPUTS[0]])
    };
    build(Comparison::AtMost, None).unwrap();
    build(Comparison::Less, Some(OPEN)).unwrap();
    let error = build(Comparison::Less, None).unwrap_err();
    assert_eq!(error.code().id(), "MR-C007");
    assert!(matches!(
        error,
        CompileError::Constraint {
            reference: AssumptionRef {
                id: AssumptionId(121),
                ..
            },
            reason: ConstraintError::Conflict {
                other: AssumptionRef {
                    id: AssumptionId(120),
                    ..
                },
                other_root: ROOT,
                ..
            },
            ..
        }
    ));
}

#[test]
fn a_proof_only_binding_revision_still_invalidates_the_plan() {
    let build = |revision| {
        let mut m = fund::build_with_sources(
            BindingSource::Column(ColumnId(6)),
            1,
            Some((revision, [ScalarValue::Integer(1), ScalarValue::Integer(0)])),
        )
        .unwrap();
        m.declare_output(ALIAS, fund::ZERO_MONEY).unwrap();
        let limit = ExpressionId(100);
        m.define_expression(limit, ExpressionIr::One).unwrap();
        m.declare_assumption(premise(
            None,
            PredicateIr::Compare {
                left: OperandIr::Input(fund::WEIGHT_A),
                op: Comparison::AtMost,
                right: OperandIr::Expression(limit),
            },
        ))
        .unwrap();
        m.attach_constraint(usage(ALIAS, ConstraintRole::RequiredStatic))
            .unwrap();
        compile_output(m.as_ir(), ALIAS).unwrap()
    };
    let a = build(1);
    let b = build(2);
    assert_eq!(a.steps(), b.steps());
    assert_eq!(a.steps().len(), 1);
    assert_ne!(a, b);
    assert_eq!(b.inputs()[0].assumption.unwrap().revision, 2);
    millrace::PreparedModel::prepare(
        &b,
        &millrace::BytecodeBackend {
            instruction_limit: 16,
        },
        millrace::Target {
            max_lanes: 1.try_into().unwrap(),
        },
    )
    .unwrap();
}

#[path = "constraints/locations.rs"]
mod locations;
