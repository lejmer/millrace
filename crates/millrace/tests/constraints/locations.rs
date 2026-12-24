use super::{OPEN, ROOT, fund, premise, usage};
use millrace::{
    AssumptionId, AssumptionRef, BinaryOperator, BindingSource, ColumnId, Comparison, CompileError,
    ConstraintError, ConstraintRole, ConstraintUseIr, Diagnostic, ExpressionId, ExpressionIr,
    InputAccess, InputBinding, InputId, InputIr, OperandIr, PredicateIr, RootId, ScalarValue,
    ValueType, compile_output, compile_outputs,
};

#[test]
fn parsed_occurrences_and_both_ir_paths_preserve_coupled_bound_diagnostics() {
    use millrace::{DiagnosticSite, SourceFile, SourceMap, SourceRevision};
    // A test adapter for CSV use sites. It has no type or proof rules.
    let file = SourceFile {
        revision: SourceRevision {
            file: 1,
            revision: 4,
        },
        text: "102,120,3,övre\n101,121,3,nedre",
    };
    let mut entries = Vec::new();
    let mut offset = 0;
    let mut parsed = Vec::new();
    for line in file.text.lines() {
        let mut fields = line.split(',');
        let root = RootId(fields.next().unwrap().parse().unwrap());
        let reference = AssumptionRef {
            id: AssumptionId(fields.next().unwrap().parse().unwrap()),
            revision: fields.next().unwrap().parse().unwrap(),
        };
        let span = file.span(offset..offset + line.len()).unwrap();
        let key = DiagnosticSite::Constraint(root, reference);
        entries.push((key, span));
        assert_eq!(SourceMap::new(vec![(key, span); 2]).err(), Some(key));
        parsed.push(ConstraintUseIr {
            root,
            reference,
            role: ConstraintRole::Required,
        });
        offset += line.len() + 1;
    }
    let map = SourceMap::new(entries).unwrap();
    assert!(file.span(0..11).is_none());
    let newer = SourceFile {
        revision: SourceRevision {
            revision: 5,
            ..file.revision
        },
        text: file.text,
    };
    let build = |op, guard, route| {
        let mut m = fund::build_model().unwrap();
        let mut direct = Vec::new();
        let a = OperandIr::Input(fund::WEIGHT_A);
        let b = OperandIr::Input(fund::WEIGHT_B);
        for (i, (root, left, op, right)) in [
            (ROOT, a, Comparison::AtMost, b),
            (fund::OUTPUTS[0], b, op, a),
        ]
        .into_iter()
        .enumerate()
        {
            let reference = AssumptionRef {
                id: AssumptionId(120 + i as u64),
                revision: 3,
            };
            let mut constraint = premise(
                if i == 1 { guard } else { None },
                PredicateIr::Compare { left, op, right },
            );
            constraint.reference = reference;
            m.declare_assumption(constraint).unwrap();
            let usage = ConstraintUseIr {
                root,
                reference,
                role: ConstraintRole::Required,
            };
            match route {
                0 => direct.push(usage),
                1 => m.attach_constraint(usage).unwrap(),
                _ => m.attach_constraint(parsed[i]).unwrap(),
            }
        }
        let mut ir = m.into_ir();
        for usage in direct {
            ir.constraints.insert(usage).unwrap();
        }
        compile_outputs(&ir, &[ROOT, fund::OUTPUTS[0]])
    };
    for (op, guard) in [
        (Comparison::AtMost, None),
        (Comparison::Less, Some(OPEN)),
        (Comparison::Less, None),
    ] {
        let result = build(op, guard, 0);
        assert_eq!(result, build(op, guard, 1));
        assert_eq!(result, build(op, guard, 2));
        if guard.is_some() || op == Comparison::AtMost {
            result.unwrap();
        } else {
            let e = result.unwrap_err();
            assert_eq!(e.code().id(), "MR-C007");
            let [primary, related] = map.locate(&e);
            assert_eq!(file.slice(primary.unwrap()), Some("101,121,3,nedre"));
            assert_eq!(file.slice(related.unwrap()), Some("102,120,3,övre"));
            assert_eq!(newer.slice(primary.unwrap()), None);
        }
    }
}

#[test]
fn a_folded_overflow_points_to_the_requirement_and_its_expression_only_when_active() {
    use millrace::{DiagnosticSite, SourceFile, SourceMap, SourceRevision};
    let text = "102,100,3\nA + B";
    let source = SourceFile {
        revision: SourceRevision {
            file: 2,
            revision: 1,
        },
        text,
    };
    let mut fields = text.lines().next().unwrap().split(',');
    let parsed = ConstraintUseIr {
        root: RootId(fields.next().unwrap().parse().unwrap()),
        reference: AssumptionRef {
            id: AssumptionId(fields.next().unwrap().parse().unwrap()),
            revision: fields.next().unwrap().parse().unwrap(),
        },
        role: ConstraintRole::Required,
    };
    let sum = ExpressionId(500);
    let locations = SourceMap::new(vec![
        (
            DiagnosticSite::Constraint(parsed.root, parsed.reference),
            source.span(0..9).unwrap(),
        ),
        (
            DiagnosticSite::Expression(sum),
            source.span(10..15).unwrap(),
        ),
    ])
    .unwrap();
    let build = |route, active| {
        let mut m = fund::build_with_sources(
            BindingSource::Column(ColumnId(6)),
            1,
            Some((1, [ScalarValue::Integer(i64::MAX), ScalarValue::Integer(1)])),
        )
        .unwrap();
        m.define_expression(
            sum,
            ExpressionIr::binary(
                BinaryOperator::Add,
                OperandIr::Input(fund::WEIGHT_A),
                OperandIr::Input(fund::WEIGHT_B),
            ),
        )
        .unwrap();
        let guard = InputId(700);
        m.declare_input(
            guard,
            InputIr::Direct(InputBinding {
                ty: ValueType::Boolean,
                source: BindingSource::Fixed(ScalarValue::Boolean(active)),
                access: InputAccess::Readable,
            }),
        )
        .unwrap();
        let operand = OperandIr::Expression(sum);
        m.declare_assumption(premise(
            Some(OperandIr::Input(guard)),
            PredicateIr::Compare {
                left: operand,
                op: Comparison::Equal,
                right: operand,
            },
        ))
        .unwrap();
        let authored = usage(ROOT, ConstraintRole::Required);
        if route != 0 {
            m.attach_constraint(if route == 1 { authored } else { parsed })
                .unwrap();
        }
        let mut ir = m.into_ir();
        if route == 0 {
            ir.constraints.insert(authored).unwrap();
        }
        compile_output(&ir, ROOT)
    };
    for active in [true, false] {
        let result = build(0, active);
        assert_eq!(result, build(1, active));
        assert_eq!(result, build(2, active));
        if active {
            let e = result.unwrap_err();
            assert!(matches!(
                e,
                CompileError::Constraint {
                    reason: ConstraintError::Undefined {
                        reason: millrace::ArithmeticError::Overflow,
                        ..
                    },
                    ..
                }
            ));
            assert_eq!(
                locations.locate(&e).map(|s| source.slice(s.unwrap())),
                [Some("102,100,3"), Some("A + B")]
            );
        } else {
            assert_eq!(
                result.unwrap().requirements()[0].condition,
                millrace::RequirementCondition::Inactive
            );
        }
    }
}
