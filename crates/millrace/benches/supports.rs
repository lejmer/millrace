#[path = "../examples/rebalance/fund.rs"]
mod fund;
#[path = "../examples/rebalance/mandate.rs"]
mod mandate;
#[path = "../examples/rebalance/research.rs"]
mod research;
#[path = "../examples/rebalance/threshold.rs"]
mod threshold;

#[path = "common/measure.rs"]
mod timing;
use millrace::{
    AssumptionCategory, AssumptionContentIr, AssumptionId, AssumptionIr, AssumptionRef,
    ConstraintIr, ConstraintRole, ConstraintUseIr, OperandIr, PredicateIr, SearchBudget,
    analyze_supports, derive_threshold, validate_outputs,
};
use timing::measure;

fn main() {
    let q = threshold::query();
    let fixed = threshold::background(10_000_000, 2500);
    for k in [4, 8, 12, 16] {
        let mut model = research::build().unwrap();
        for i in 4..k {
            let reference = AssumptionRef {
                id: AssumptionId(400 + i),
                revision: 1,
            };
            model
                .declare_assumption(AssumptionIr {
                    reference,
                    name: "also open".into(),
                    category: AssumptionCategory::Scenario,
                    statement: "open".into(),
                    rationale: "measure independent candidate IDs".into(),
                    scope: "decision".into(),
                    origin: file!().into(),
                    content: AssumptionContentIr::Constraint(ConstraintIr {
                        guard: None,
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
        }
        let selection = validate_outputs(model.as_ir(), &[q.root]).unwrap();
        let domain = research::domain(&[1, 2]);
        println!("candidates={k}");
        let report = measure("search", false, || {
            let proof = derive_threshold(&selection, q, &fixed, 128).unwrap();
            let report = analyze_supports(
                proof,
                domain,
                SearchBudget {
                    subsets: 1 << k,
                    ..research::BUDGET
                },
            )
            .unwrap();
            assert_eq!(report.subset_count(), 1 << k);
            assert_eq!(report.minimal_supports().count(), 2 * (k - 3) as usize);
            report
        });
        println!("regions={}", report.regions().len());
    }
}
