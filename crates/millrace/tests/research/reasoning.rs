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

            let checkpoint = search.checkpoint([7; 32]);

            search = Search::restore(search.into_table(), [7; 32], &checkpoint).unwrap();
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

    let mut malformed = result[0].clone();

    malformed.removals.last_mut().unwrap().0 = usize::MAX;
    assert!(!malformed.verify(s.table()));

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
        trust: Default::default(),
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

    let downstream = Rule {
        id: "sizing".into(),
        target: "sizing".into(),
        dependencies: vec!["exchange".into()],
        ..first.clone()
    };

    let mut revision = corrected.clone();

    revision.dependencies.push("sizing".into());

    let circular = Register::build(vec![revision, first.clone(), second.clone(), downstream.clone()]).unwrap();
    let mut withdrawn = corrected.clone();

    withdrawn.value = Content::Unresolved;
    withdrawn.alternatives.clear();

    let revoked = Register::build(vec![withdrawn, first.clone(), second.clone(), downstream.clone()]).unwrap();

    let mut vendor = second.clone();

    vendor.category = "attestation".into();
    vendor.evidence = vec!["venue publication".into()];
    vendor.trust.expires = Some(22);

    let mut frozen = downstream.clone();

    frozen.available = 10;
    frozen.trust.revisions.insert(vendor.id.clone(), 1);

    let mut amended = vendor.clone();

    amended.available = 19;
    amended.revision = 2;

    let expired = Register::build(vec![first.clone(), vendor.clone(), frozen.clone()]).unwrap();
    let replaced = Register::build(vec![first.clone(), vendor.clone(), amended, frozen.clone()]).unwrap();

    vendor.trust.withdrawn = Some(15);

    let suspended = Register::build(vec![first.clone(), vendor, frozen]).unwrap();
    let registry = Register::build(vec![corrected, first, second, downstream]).unwrap();

    let c = Context {
        observer: 3,
        information: 2,
        effective: 11,
        known: 12,
        entity: 4,
    };

    let effective = registry.evidence(["sizing".to_owned()], c).unwrap();
    let later = Context { known: 20, ..c };

    for (history, cutoff) in [(&expired, 22), (&replaced, 19), (&suspended, 15)] {
        let query = |known| history.evidence(["sizing".to_owned()], Context { known, ..c });

        assert!(query(cutoff - 1).is_ok());
        assert!(query(cutoff).is_err());
        assert!(query(12).is_ok());
    }

    for history in [&circular, &revoked] {
        assert!(history.evidence(["sizing".to_owned()], c).is_ok());
        assert!(history.evidence(["sizing".to_owned()], later).is_err());
    }

    assert!(matches!(
        circular.evidence(["sizing".to_owned()], later),
        Err(Conflict::Circular(_))
    ));

    assert_eq!(
        effective.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        ["exchange", "sizing"]
    );

    assert_eq!(registry.consumers("exchange", c).count(), 1);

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
        assert_eq!(registry.consumers("exchange", ctx).count(), 0);
        assert!(registry.evidence(["sizing".to_owned()], ctx).is_err());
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

#[test]
fn historical_sweep_agrees_with_pairwise_scope_and_time_checks() {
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
        trust: Default::default(),
    };

    let selectors = [None, Some(0), Some(1)];

    let rules: Vec<_> = (0..27)
        .map(|i| Rule {
            entity: selectors[i % 3],
            information: selectors[i / 3 % 3],
            private_to: selectors[i / 9],
            ..first.clone()
        })
        .collect();

    let agrees = |x: Option<u64>, y: Option<u64>| x.is_none() || y.is_none() || x == y;

    for a in &rules {
        for b in &rules {
            let compatible = agrees(a.entity, b.entity)
                && agrees(a.information, b.information)
                && agrees(a.private_to, b.private_to);

            for start in [99, 100] {
                let other = Rule { id: "other".into(), start, end: 200, ..b.clone() };
                let result = Register::build(vec![a.clone(), other]);

                assert_eq!(matches!(result, Err(Conflict::Overlap(..))), compatible && start < 100);
            }
        }
    }

    let changed = Rule {
        revision: 2,
        start: 10,
        end: 15,
        available: 4,
        ..first.clone()
    };

    let other = Rule {
        id: "strong".into(),
        priority: 1,
        overrides: vec![(first.id.clone(), 1)],
        start: 5,
        end: 12,
        ..first.clone()
    };

    assert!(matches!(
        Register::build(vec![first.clone(), changed.clone(), other]),
        Err(Conflict::Overlap(..))
    ));

    let history = Register::build(vec![changed, first]).unwrap();

    for (effective, known, expected) in [(12, 3, 1), (12, 4, 2), (15, 5, 1)] {
        let c = Context {
            effective,
            known,
            entity: 0,
            information: 0,
            observer: 0,
        };

        assert_eq!(history.resolve("lot", c).unwrap().revision, expected);
    }
}

#[test]
fn restore_rejects_stale_partitions_and_retries_failed_writes() {
    let table = |positive| {
        let mut p = Partition::new(1);

        p.push(true, |_| Ok::<_, ()>(true)).unwrap();
        p.push(positive, |_| Ok::<_, ()>(false)).unwrap();

        p
    };

    let mut s = Search::new(table(false));

    s.advance(1, &|| false, |_| panic!());
    assert_eq!(s.try_advance(1, &|| false, |_| Err("closed")), Err("closed"));

    let mut bytes = s.checkpoint([0; 32]);

    assert!(Search::restore(table(true), [0; 32], &bytes).is_none());
    assert!(Search::restore(table(false), [1; 32], &bytes).is_none());

    let mut s = Search::restore(table(false), [0; 32], &bytes).unwrap();
    let mut saved = None;

    s.advance(1, &|| false, |p| saved = Some(p));
    assert!(saved.unwrap().verify(s.table()) && s.complete());
    bytes[0] ^= 1;
    assert!(Search::restore(table(false), [0; 32], &bytes).is_none());
}
