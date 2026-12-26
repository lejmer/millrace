use super::*;
use millrace::{
    BinaryOperator as Op, ColumnId, ExpressionId, ExpressionIr as Expr, InputBinding, InputId, InputIr, ModelIr,
    OperandIr as Arg, QuantityType, Rational as Q, RootId, ScalarValue, Unit, validate_outputs,
};
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn compare_every_small_truth_table_to_brute_force() {
    for target in 0u16..256 {
        let mut table = Partition::new(3);

        for i in 0..8 {
            table.push(target & (1 << i) != 0, |j| Ok::<_, ()>(i & (1 << j) != 0)).unwrap();
        }

        let mut search = Search::new(table);

        search.advance(100, &|| true, |_| panic!());
        assert_eq!(search.visited, 0);

        let mut answers = vec![];

        while !search.complete() {
            search.advance(1, &|| false, |p| answers.push(p));
        }

        let mut actual = BTreeSet::new();

        for proof in answers {
            assert!(proof.verify(search.table()));
            assert!(actual.insert(proof.removals.iter().fold(0usize, |x, (i, _)| x | (1 << i))));
        }

        let sufficient = |mask: usize| (0usize..8).all(|i| i & mask != mask || target & (1 << i) != 0);

        let expected = (0usize..8)
            .filter(|&m| sufficient(m) && (0..3).all(|i| m & (1 << i) == 0 || !sufficient(m ^ (1 << i))))
            .collect();

        assert_eq!(actual, expected);
    }
}

#[test]
fn every_member_across_three_words_is_necessary() {
    let mut table = Partition::new(130);

    for i in 0..=130 {
        table.push(i == 130, |j| Ok::<_, ()>(i != j)).unwrap();
    }

    let mut s = Search::new(table);

    s.advance(70, &|| false, |_| panic!());
    assert!(!s.complete());

    let mut result = vec![];

    s.advance(100, &|| false, |x| result.push(x));
    assert!(s.complete());
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].removals.len(), 130);
    assert!(result[0].verify(s.table()));
    result[0].removals[64].1 = 63;
    assert!(!result[0].verify(s.table()));
}

#[test]
fn undefined_and_unreachable_are_never_proofs() {
    use Evaluation::*;

    let judge = |x: &[Evaluation]| Quantifier::new(x).advance(9, &|| false);

    assert_eq!(judge(&[Contradiction]), Verdict::Inconsistent);
    assert_eq!(judge(&[GuardFalse, Contradiction]), Verdict::Unreachable);
    assert_eq!(judge(&[Undefined, Value(true)]), Verdict::Open);
    assert_eq!(judge(&[Unknown]), Verdict::Open);

    let mut q = Quantifier::new(&[Value(false), Value(true)]);

    assert_eq!(q.advance(1, &|| false), Verdict::Open);
    assert_eq!(q.evidence().negative, Some(0));
    assert_eq!(q.advance(1, &|| false), Verdict::Contingent);
    assert_eq!(judge(&[Value(true)]), Verdict::Entailed);
    assert_eq!(judge(&[Value(false)]), Verdict::NegationEntailed);
}

#[test]
fn vintage_visibility_priority_and_conflicting_origins() {
    let first = Rule {
        id: "default".into(),
        revision: 1,
        target: "lot".into(),
        category: "rule".into(),
        statement: "lot".into(),
        unit: "shares".into(),
        rationale: "venue".into(),
        origin: "source".into(),
        value: Content::Integer(1),
        start: 0,
        end: 100,
        available: 0,
        entity: None,
        information: None,
        private_to: None,
        priority: 0,
        overrides: vec![],
        alternatives: vec![1, 2, 3],
        calibration: None,
        evidence: vec![],
        dependencies: vec![],
    };

    let second = Rule {
        id: "exchange".into(),
        origin: "file".into(),
        priority: 1,
        overrides: vec![("default".into(), 1)],
        entity: Some(4),
        information: Some(2),
        private_to: Some(3),
        start: 10,
        end: 15,
        available: 8,
        value: Content::Integer(2),
        ..first.clone()
    };

    let corrected = Rule {
        revision: 2,
        available: 20,
        value: Content::Integer(3),
        ..second.clone()
    };

    let other = Rule {
        id: "override".into(),
        origin: "other".into(),
        ..second.clone()
    };

    assert_eq!(
        Register::build(vec![first.clone(), second.clone(), other]).unwrap_err(),
        Conflict::Overlap("file".into(), "other".into())
    );

    let missing = Rule { overrides: vec![], ..second.clone() };

    assert!(matches!(
        Register::build(vec![first.clone(), missing]),
        Err(Conflict::Overlap(..))
    ));

    let registry = Register::build(vec![corrected, first, second]).unwrap();

    let c = Context {
        observer: 3,
        information: 2,
        effective: 11,
        known: 12,
        entity: 4,
    };

    let value = |c| registry.resolve("lot", c).unwrap().value.clone();

    assert_eq!(value(c), Content::Integer(2));
    assert_eq!(value(Context { known: 20, ..c }), Content::Integer(3));

    for ctx in [
        Context { observer: 9, ..c },
        Context { known: 7, ..c },
        Context { information: 0, ..c },
        Context { effective: 15, ..c },
        Context { entity: 0, ..c },
    ] {
        assert_eq!(value(ctx), Content::Integer(1));
        assert_eq!(registry.search(ctx, "exchange").count(), 0);
    }
}

#[test]
fn exact_slopes_keep_both_edges_of_a_shared_value() {
    use sensitivity::*;

    let mut m = ModelIr::default();
    let x = InputId(1);
    let v = Arg::Input(x);
    let ty = QuantityType::rational(Unit::Scalar);

    m.inputs.insert(x, InputIr::Direct(InputBinding::column(ColumnId(1), ty)));

    let alias = InputId(2);

    m.inputs.insert(alias, InputIr::Direct(InputBinding::column(ColumnId(1), ty)));

    let z = Arg::Expression(ExpressionId(1));

    for (i, e) in [
        Expr::Zero(ty),
        Expr::binary(Op::Multiply, v, v),
        Expr::binary(Op::Subtract, z, v),
        Expr::binary(Op::Max, z, Arg::Expression(ExpressionId(3))),
        Expr::Floor(v),
        Expr::binary(Op::Divide, v, z),
        Expr::binary(Op::Multiply, v, Arg::Input(alias)),
    ]
    .into_iter()
    .enumerate()
    {
        let id = ExpressionId(i as u64 + 1);

        m.expressions.insert(id, e);
        m.roots.insert(RootId(i as u64 + 1), id);
    }

    let slope = |i, value| {
        let root = RootId(i);
        let s = validate_outputs(&m, &[root]).unwrap();

        differentiate(&s, root, x, &BTreeMap::from([(ColumnId(1), ScalarValue::Integer(value))]), 10)
    };

    let square = slope(2, 7).unwrap();

    assert_eq!(square.result.left, Q::from(14));
    assert_eq!(square.steps[0].1, Rule::Twice(v));
    assert_eq!(slope(7, 7).unwrap().result, square.result);

    let kink = slope(4, 0).unwrap();

    assert_eq!((kink.result.left, kink.result.right), ((-1).into(), 0.into()));
    assert!(matches!(slope(5, 2), Err(Open::Boundary(_))));
    assert!(matches!(slope(6, 2), Err(Open::Arithmetic(_))));
    assert_eq!(finite_change(5.into(), 4.into()), Ok((-1).into()));

    assert_eq!(
        uniform_indicator(Q::new(1, 2).unwrap(), Q::new(1, 4).unwrap()),
        Ok((Some(0.into()), 1.into()))
    );
}
