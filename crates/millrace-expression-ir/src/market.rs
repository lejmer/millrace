use crate::dynamics::ReadIr;
use millrace_symbols::market::{ResourceChange, Service};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum MarketOpIr<X = ReadIr> {
    Supply {
        position: u32,
        change: ResourceChange,
        quantity: X,
    },
    Move {
        from: u32,
        to: u32,
        quantity: X,
    },
    Mark {
        instrument: u32,
        price: X,
    },
    Service {
        claim: u32,
        operation: Service,
        amount: Option<X>,
    },
    Convert {
        quote: u32,
        from: u32,
        to: u32,
        amount: X,
    },
    Place {
        ticket: u32,
        rank: u32,
        quantity: X,
        limit: X,
    },
    Amend {
        ticket: u32,
        rank: u32,
        quantity: X,
        limit: X,
    },
    Withdraw {
        ticket: u32,
    },
    Solve {
        problem: u32,
    },
    Invoke {
        endpoint: millrace_symbols::institutions::Endpoint,
        rank: u32,
    },
    Clear {
        venue: u32,
    },
}
