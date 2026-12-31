use super::*;
use millrace_bytecode_verifier::procedure::verify_with_invariants;
use millrace_execution_ir::procedure::Procedure;
use millrace_expression_ir::routine::Builtin;
use millrace_source::{SourceFile, SourceRevision};
use millrace_symbols::{Domain, Measure};

#[test]
fn first_demand_keeps_zero_trip_overflow_and_work_limits() {
    let file = SourceFile {
        revision: SourceRevision { file: 1, revision: 0 },
        text: "abcdefghi",
    };

    let ty = Type::Number(Domain::Int, Measure::default());
    let literal = |i, n| Step::Set(i, Op::Literal(V::Num(Number::Int(n))));
    let add = |out, a, b| Step::Set(out, Op::Apply(Builtin::Add, Box::new([a, b]), Some(Domain::Int)));

    let body = [
        literal(2, 0),
        literal(3, 0),
        Step::Iterate {
            item: 4,
            source: 2,
            end: Some(0),
            inclusive: false,
            exit: 7,
        },
        literal(5, 1),
        add(6, 1, 5),
        add(3, 3, 6),
        Step::Advance(2),
        Step::Return(3),
    ];

    let f = Procedure {
        callable: true,
        name: "count".into(),
        parameters: vec![
            ("n".into(), ty.clone(), false),
            ("x".into(), ty.clone(), false),
        ]
        .into(),
        slots: vec![ty.clone(); 7],
        result: ty,
        steps: body
            .into_iter()
            .enumerate()
            .map(|(i, s)| (file.span(i..i + 1).unwrap(), s))
            .collect(),
    };

    let plan = ProcedurePlan { ports: vec![], routines: vec![f], roots: vec![] };

    for optimize in [false, true] {
        let code = verify_with_invariants(emit_procedures(&plan, 8).unwrap(), optimize).unwrap();
        let instructions = &code.code().routines[0];

        assert_eq!(matches!(instructions[4], I::Invariant), optimize);
        assert!(matches!(instructions[5], I::Eval));
        assert!(matches!(plan.routines[0].steps[4].1, Step::Set(6, _)));
        assert!(matches!(plan.routines[0].steps[5].1, Step::Set(3, _)));

        let mut machine = Machine::worker_for(Arc::new(code), Limits { work: 5, ..Limits::default() });
        let mut run = |n, x| machine.evaluate(0, &[V::Num(Number::Int(n)), V::Num(Number::Int(x))]);

        assert!(matches!(run(0, i64::MAX), Ok(V::Num(Number::Int(0)))));
        assert!(matches!(run(4, 2), Ok(V::Num(Number::Int(12)))));
        assert_eq!(run(2, i64::MAX).unwrap_err().site, file.span(4..5));
        assert!(matches!(run(5, 1).unwrap_err().cause, Cause::Limit));
        assert!(matches!(run(1, 7), Ok(V::Num(Number::Int(8)))));
    }
}
