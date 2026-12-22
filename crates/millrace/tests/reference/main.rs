mod adapter;
mod contracts;
mod fixture;
mod vm;

#[path = "../../examples/rebalance/fund.rs"]
mod fund;

use adapter::ScalarBackend;
use millrace::{ExecutionPlan, compile_outputs};
use millrace_backend::{Backend, Target};
use millrace_vm::BytecodeBackend;

const VM: BytecodeBackend = BytecodeBackend {
    instruction_limit: 100_000,
};

fn backends() -> [&'static dyn Backend; 2] {
    [&ScalarBackend, &VM]
}

fn target(width: usize) -> Target {
    Target {
        max_lanes: width.try_into().unwrap(),
    }
}

fn fund_plan() -> ExecutionPlan {
    let model = fund::build_model().unwrap();
    compile_outputs(model.as_ir(), &fund::OUTPUTS).unwrap()
}
