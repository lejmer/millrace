mod adapter;
mod cases;
mod comparison;
mod conformance;
mod contracts;
mod fixture;
mod projection;
mod runtime;
mod scale;
mod vm;

#[path = "../../examples/rebalance/fund.rs"]
mod fund;

use adapter::ScalarBackend;
use cases::{VM, backends, fund_plan, target};
