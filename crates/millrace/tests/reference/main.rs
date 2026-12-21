mod adapter;
mod contracts;
mod fixture;

#[path = "../../examples/rebalance/fund.rs"]
mod fund;

use adapter::ScalarBackend;
use millrace::{ExecutionPlan, compile_outputs};
use millrace_backend::Target;

fn target(width: usize) -> Target {
    Target {
        max_lanes: width.try_into().unwrap(),
    }
}

fn fund_plan() -> ExecutionPlan {
    let model = fund::build_model().unwrap();
    compile_outputs(model.as_ir(), &fund::OUTPUTS).unwrap()
}
