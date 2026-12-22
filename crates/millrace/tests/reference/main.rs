mod adapter;
mod cases;
mod conformance;
mod contracts;
mod fixture;
mod runtime;
mod vm;

#[path = "../../examples/rebalance/fund.rs"]
mod fund;

use adapter::ScalarBackend;
use cases::{VM, backends, fund_plan, target};
