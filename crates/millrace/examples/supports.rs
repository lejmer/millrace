#[path = "rebalance/fund.rs"]
mod fund;
#[path = "rebalance/mandate.rs"]
mod mandate;
#[path = "rebalance/research.rs"]
mod research;
#[path = "rebalance/threshold.rs"]
mod threshold;

use millrace::{analyze_supports, derive_threshold, validate_outputs};
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let model = research::build()?;
    let q = threshold::query();
    let fixed = threshold::background(10_000_000, 2500);
    let selection = validate_outputs(model.as_ir(), &[q.root])?;
    for parameters in [&[1, 2][..], &[1, 2, 3]] {
        let proof = derive_threshold(&selection, q, &fixed, 128).map_err(|e| format!("{e:?}"))?;
        let report = analyze_supports(proof, research::domain(parameters), research::BUDGET)
            .map_err(|e| format!("{e:?}"))?;
        println!(
            "Lot domain {parameters:?}. {} exact regions, {} subsets.",
            report.regions().len(),
            report.subset_count()
        );
        let names = |mask: usize| {
            report
                .candidates()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, r)| model.as_ir().assumptions.get(r.id).unwrap().name.as_ref())
                .collect::<Vec<_>>()
                .join(", ")
        };
        // The second query illustrates interruption without claiming a
        // complete classification from a partial list of minimal supports.
        let proof = derive_threshold(&selection, q, &fixed, 128).map_err(|e| format!("{e:?}"))?;
        let mut sparse = millrace::MinimalSearch::new(
            proof,
            research::domain(parameters),
            research::BUDGET.regions,
        )
        .map_err(|e| format!("{e:?}"))?;
        let mut masks = Vec::new();
        let mut visits = sparse.advance(1, |mask| masks.push(mask));
        println!(
            "After one branch the remaining search is {:?}",
            sparse.frontier()
        );
        visits += sparse.advance(research::BUDGET.subsets - 1, |mask| masks.push(mask));
        if !sparse.is_complete() {
            return Err(format!("Open branches {:?}", sparse.frontier()).into());
        }
        masks.sort_unstable();
        assert!(report.minimal_supports().eq(masks));
        println!("Resumed search confirmed the minimal supports in {visits} visits.");
        for mask in report.minimal_supports() {
            println!(
                "Sufficient for submission under this model with {}",
                names(mask)
            );
            for (i, case) in report.deletions(mask) {
                println!(
                    "  Without {} no order when open={}, lot={}, return={}/{}",
                    names(1 << i),
                    case.guard,
                    case.parameter,
                    case.variable.numerator(),
                    case.variable.denominator()
                );
            }
        }
    }
    Ok(())
}
