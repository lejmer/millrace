#[path = "../examples/rebalance/fund.rs"]
mod fund;
#[path = "../examples/rebalance/mandate.rs"]
mod mandate;
#[path = "../examples/rebalance/research.rs"]
mod research;
#[path = "../examples/rebalance/threshold.rs"]
mod threshold;

use millrace::{
    BytecodeBackend, Column, ColumnData, ColumnId, DomainError, InstanceId, Observation,
    PremiseStatus, PreparedModel, Rational, SearchBudget, SearchError, Selection, SubsetOutcome,
    Target, analyze_supports, derive_threshold, lower_to_execution_plan, validate_outputs,
};

#[test]
fn all_subsets_and_removals_agree_with_every_vm_cell() {
    let model = research::build().unwrap();
    let q = threshold::query();
    let fixed = threshold::background(10_000_000, 2500);
    let selection = validate_outputs(model.as_ir(), &[q.root]).unwrap();
    let plan = lower_to_execution_plan(&selection);
    let vm = BytecodeBackend {
        instruction_limit: 1024,
    };
    let prepared = PreparedModel::prepare(
        &plan,
        &vm,
        Target {
            max_lanes: 5.try_into().unwrap(),
        },
    )
    .unwrap();
    for (parameters, expected) in [(&[1, 2][..], vec![7, 9]), (&[1, 2, 3][..], vec![7, 13])] {
        let proof = derive_threshold(&selection, q, &fixed, 128).unwrap();
        let report =
            analyze_supports(proof, research::domain(parameters), research::BUDGET).unwrap();
        assert_eq!(report.subset_count(), 16);
        assert_eq!(report.minimal_supports().collect::<Vec<_>>(), expected);
        let rows = report.regions();
        let n = rows.len();
        let mut run = prepared
            .start(
                (0..n).map(|i| InstanceId(i as u64 + 1)).collect(),
                [
                    (ColumnId(1), ColumnData::Integer(vec![10_000_000; n].into())),
                    (
                        ColumnId(2),
                        ColumnData::Rational(vec![Rational::new(2, 5).unwrap(); n].into()),
                    ),
                    (
                        ColumnId(3),
                        ColumnData::Rational(vec![Rational::new(3, 10).unwrap(); n].into()),
                    ),
                    (
                        ColumnId(4),
                        ColumnData::Rational(rows.iter().map(|r| r.witness.variable).collect()),
                    ),
                    (ColumnId(5), ColumnData::Integer(vec![2500; n].into())),
                    (
                        ColumnId(6),
                        ColumnData::Integer(rows.iter().map(|r| r.witness.parameter).collect()),
                    ),
                    (
                        ColumnId(7),
                        ColumnData::Boolean(rows.iter().map(|r| r.witness.guard).collect()),
                    ),
                ],
                n,
            )
            .unwrap();
        let batch = run
            .activate(Selection::Dense { start: 0, count: n })
            .unwrap();
        let Some(Column::Integer(lots)) = batch.column(q.root) else {
            panic!()
        };
        for (r, lot) in rows.iter().zip(lots) {
            assert!(r.admitted);
            assert_eq!(r.prediction, *lot >= 1);
            let w = r.witness;
            assert!(std::ptr::eq(report.region(w).unwrap(), r));
            assert_eq!(
                r.prediction,
                w.guard && w.variable >= Rational::new(w.parameter, 480).unwrap()
            );
            assert_eq!(
                r.candidates,
                usize::from(w.guard)
                    | (usize::from(w.variable >= Rational::new(1, 480).unwrap()) << 1)
                    | (usize::from(w.parameter == 1) << 2)
                    | (usize::from(w.variable >= Rational::new(1, 240).unwrap()) << 3)
            );
        }
        for mask in 0..16 {
            for truth in [false, true] {
                let found = rows
                    .iter()
                    .any(|r| r.prediction == truth && r.candidates & mask == mask);
                assert_eq!(report.witness(mask, truth).is_some(), found);
            }
        }
        for mask in expected {
            assert_eq!(report.outcome(mask), Some(SubsetOutcome::Entailed));
            assert_eq!(report.deletions(mask).count(), mask.count_ones() as usize);
            for (i, case) in report.deletions(mask) {
                let r = rows.iter().find(|r| r.witness == case).unwrap();
                assert!(!r.prediction);
                assert_eq!(r.candidates & mask, mask ^ (1 << i));
            }
        }
        if parameters.len() == 3 {
            assert_eq!(report.witness(9, false).unwrap().parameter, 3);
        }
    }
}

#[test]
fn no_guarantee_on_an_incomplete_search_or_arithmetic_uncertainty() {
    let model = research::build().unwrap();
    let q = threshold::query();
    let fixed = threshold::background(10_000_000, 2500);
    let selection = validate_outputs(model.as_ir(), &[q.root]).unwrap();
    let prove = |steps, budget, den| {
        let mut domain = research::domain(&[1, 2]);
        domain.max_denominator = den;
        analyze_supports(
            derive_threshold(&selection, q, &fixed, steps).unwrap(),
            domain,
            budget,
        )
    };
    let b = research::BUDGET;
    assert!(matches!(
        prove(2, b, 1000000),
        Err(SearchError::OpenStep(_))
    ));
    assert!(matches!(
        prove(64, SearchBudget { subsets: 15, ..b }, 1000000),
        Err(SearchError::SubsetLimit { .. })
    ));
    assert!(matches!(
        prove(64, SearchBudget { regions: 5, ..b }, 1000000),
        Err(SearchError::RegionLimit)
    ));
    assert!(matches!(
        prove(64, b, i64::MAX),
        Err(SearchError::Domain(DomainError::PossibleOverflow(_)))
    ));
    let report = prove(64, b, 1000000).unwrap();
    assert_eq!(
        report
            .tests()
            .last()
            .unwrap()
            .status(Observation::default()),
        PremiseStatus::Unknown
    );
}

#[test]
fn changed_background_recomputes_supports_and_excludes_vacuous_sets() {
    let model = research::build().unwrap();
    let q = threshold::query();
    let selection = validate_outputs(model.as_ir(), &[q.root]).unwrap();
    for (wealth, price, masks) in [(20_000_000, 2500, vec![3, 9]), (10_000_000, 5000, vec![13])] {
        let fixed = threshold::background(wealth, price);
        let proof = derive_threshold(&selection, q, &fixed, 128).unwrap();
        let report = analyze_supports(proof, research::domain(&[1, 2]), research::BUDGET).unwrap();
        assert_eq!(report.minimal_supports().collect::<Vec<_>>(), masks);
    }
    let fixed = threshold::background(10_000_000, 2500);
    let proof = derive_threshold(&selection, q, &fixed, 128).unwrap();
    let mut domain = research::domain(&[1, 2]);
    domain.upper = 0.into();
    let report = analyze_supports(proof, domain, research::BUDGET).unwrap();
    assert_eq!(report.outcome(0), Some(SubsetOutcome::Refuted));
    assert_eq!(report.outcome(9), Some(SubsetOutcome::Empty));
    assert_eq!(report.minimal_supports().count(), 0);
}

#[test]
fn guarded_candidates_are_implications_and_missing_observations_stay_unknown() {
    use millrace::{
        AssumptionCategory, AssumptionContentIr, AssumptionId, AssumptionIr, AssumptionRef,
        ConstraintIr, ConstraintRole, ConstraintUseIr, OperandIr, PredicateIr,
    };
    let mut model = research::build().unwrap();
    let reference = AssumptionRef {
        id: AssumptionId(999),
        revision: 1,
    };
    let q = threshold::query();
    model
        .declare_assumption(AssumptionIr {
            reference,
            name: "conditional".into(),
            category: AssumptionCategory::Scenario,
            statement: "access if applicable".into(),
            scope: "decision".into(),
            rationale: "test implication".into(),
            origin: file!().into(),
            content: AssumptionContentIr::Constraint(ConstraintIr {
                guard: Some(OperandIr::Input(fund::OPEN)),
                predicate: PredicateIr::Holds(OperandIr::Input(fund::OPEN)),
            }),
        })
        .unwrap();
    model
        .attach_constraint(ConstraintUseIr {
            root: q.root,
            reference,
            role: ConstraintRole::Candidate,
        })
        .unwrap();
    let selection = validate_outputs(model.as_ir(), &[q.root]).unwrap();
    let fixed = threshold::background(10_000_000, 2500);
    let proof = derive_threshold(&selection, q, &fixed, 128).unwrap();
    let report = analyze_supports(proof, research::domain(&[1, 2]), research::BUDGET).unwrap();
    assert_eq!(report.subset_count(), 32);
    let t = report.tests().last().unwrap();
    assert_eq!(t.status(Observation::default()), PremiseStatus::Unknown);
    let closed = Observation {
        guard: Some(false),
        ..Observation::default()
    };
    assert_eq!(t.status(closed), PremiseStatus::Inapplicable);
    assert_eq!(t.evidence(closed), None);
    assert_eq!(report.minimal_supports().collect::<Vec<_>>(), [7, 9]);
}

#[path = "reference/candidates.rs"]
mod candidates;

#[test]
fn sparse_search_resumes_and_matches_dense_evidence_for_every_mask() {
    use millrace::MinimalSearch;
    let q = threshold::query();
    let fixed = threshold::background(10_000_000, 2500);
    for k in [4, 8, 12, 16] {
        let model = candidates::expanded(k);
        let selection = validate_outputs(model.as_ir(), &[q.root]).unwrap();
        let derive = || derive_threshold(&selection, q, &fixed, 128).unwrap();
        for empty in [false, true] {
            let mut domain = research::domain(&[1, 2, 3]);
            if empty {
                domain.upper = 0.into();
            }
            let dense = analyze_supports(
                derive(),
                domain,
                SearchBudget {
                    subsets: 1 << k,
                    ..research::BUDGET
                },
            )
            .unwrap();
            let mut sparse =
                MinimalSearch::new(derive(), domain, research::BUDGET.regions).unwrap();
            assert!(sparse.candidates().eq(dense.candidates()));
            assert_eq!(sparse.advance(0, |_| panic!()), 0);
            assert_eq!(sparse.frontier().len(), 1);
            let mut found = Vec::new();
            while !sparse.is_complete() {
                assert_eq!(sparse.advance(1, |m| found.push(m)), 1);
                assert!(sparse.frontier().len() <= k as usize);
                for m in dense.minimal_supports().filter(|m| !found.contains(m)) {
                    assert_eq!(
                        sparse
                            .frontier()
                            .iter()
                            .filter(|b| m & b.required == b.required
                                && m & !(b.required | b.optional) == 0)
                            .count(),
                        1
                    );
                }
            }
            found.sort_unstable();
            assert_eq!(found, dense.minimal_supports().collect::<Vec<_>>());
            for m in 0..=dense.subset_count() {
                assert_eq!(sparse.outcome(m), dense.outcome(m));
                for prediction in [false, true] {
                    assert_eq!(sparse.witness(m, prediction), dense.witness(m, prediction));
                }
            }
        }
    }
}

#[test]
fn sparse_search_is_bounded_by_mask_width_without_a_power_set_allocation() {
    let q = threshold::query();
    let fixed = threshold::background(10_000_000, 2500);
    for k in [usize::BITS, usize::BITS + 1] {
        let model = candidates::expanded(k.into());
        let selection = validate_outputs(model.as_ir(), &[q.root]).unwrap();
        let proof = derive_threshold(&selection, q, &fixed, 128).unwrap();
        let result = millrace::MinimalSearch::new(proof, research::domain(&[1, 2]), 512);
        if k > usize::BITS {
            assert!(matches!(result, Err(SearchError::SubsetLimit { .. })));
        } else {
            let mut search = result.unwrap();
            let mut count = 0;
            search.advance(4096, |_| count += 1);
            assert!(search.is_complete());
            assert_eq!(count, 2 * (k - 3));
        }
    }
}
