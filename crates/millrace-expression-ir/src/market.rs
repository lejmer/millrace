use crate::dynamics::ReadIr;
use millrace_symbols::market::{ResourceChange, Service};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum MarketOpIr<X = ReadIr> {
    Supply {
        position: usize,
        change: ResourceChange,
        quantity: X,
    },
    Move {
        from: usize,
        to: usize,
        quantity: X,
    },
    Mark {
        instrument: usize,
        price: X,
    },
    Service {
        claim: usize,
        operation: Service,
        amount: Option<X>,
    },
    Convert {
        quote: usize,
        from: usize,
        to: usize,
        amount: X,
    },
    Place {
        ticket: usize,
        rank: usize,
        quantity: X,
        limit: X,
    },
    Amend {
        ticket: usize,
        rank: usize,
        quantity: X,
        limit: X,
    },
    Withdraw {
        ticket: usize,
    },
    Solve {
        problem: usize,
    },
    Invoke {
        endpoint: millrace_symbols::institutions::Endpoint,
        rank: usize,
    },
    Clear {
        venue: usize,
    },
}
