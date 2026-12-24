mod adapter;
mod cases;
mod comparison;
mod conformance;
mod contracts;
mod fixture;
#[path = "../../examples/rebalance/mandate.rs"]
mod mandate;
mod projection;
mod requirements;
mod runtime;
mod scale;
mod vm;

#[path = "../../examples/rebalance/fund.rs"]
mod fund;

use adapter::ScalarBackend;
use cases::{VM, backends, fund_plan, target};
