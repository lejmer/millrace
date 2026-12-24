#[path = "../examples/rebalance/fund.rs"]
mod fund;
#[path = "../examples/rebalance/mandate.rs"]
mod mandate;
#[path = "../examples/rebalance/research.rs"]
mod research;
#[path = "../examples/rebalance/threshold.rs"]
mod threshold;

#[path = "../tests/reference/candidates.rs"]
mod candidates;
#[path = "common/measure.rs"]
mod timing;
use millrace::{MinimalSearch, SearchBudget, analyze_supports, derive_threshold, validate_outputs};
use timing::measure;

fn main() {
    let q = threshold::query();
    let fixed = threshold::background(10_000_000, 2500);
    for k in [4, 8, 12, 16] {
        let model = candidates::expanded(k);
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
        let visits = measure("minimal", false, || {
            let proof = derive_threshold(&selection, q, &fixed, 128).unwrap();
            let mut search = MinimalSearch::new(proof, domain, research::BUDGET.regions).unwrap();
            let mut found = 0;
            let visits = search.advance(1 << k, |_| found += 1);
            assert!(search.is_complete());
            assert_eq!(found, 2 * (k - 3));
            (search, visits)
        });
        println!("visited={}", visits.1);
    }
}
