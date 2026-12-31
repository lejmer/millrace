//! A mandate controls delegated activity. Accounts and custody remain
//! with their legal owners across changes of representative.
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Institutions {
    pub mandates: Vec<Mandate>,
    pub desks: Vec<CreditDesk>,
    pub shops: Vec<Workshop>,
    pub books: Vec<OrderBook>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mandate {
    pub account: usize,
    pub active: bool,
    /// Dedicated bid and ask, in that order. Never shared with direct orders.
    pub tickets: Option<[usize; 2]>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreditDesk {
    pub lender: usize,
    pub borrower: usize,
    pub ceiling: i64,
    pub capacity: usize,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workshop {
    pub producer: usize,
    pub position: usize,
    pub worker: usize,
    pub wage: i64,
    pub product: i64,
    pub price: i64,
    pub period: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrderBook {
    pub venue: usize,
    pub lottery: u64,
    pub tape: Vec<(usize, u64)>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Endpoint {
    Enter(usize),
    Exit(usize),
    Replace(usize),
    Borrow(usize),
    RepayAvailable(usize),
    Refinance(usize),
    Default(usize),
    Recover(usize),
    WriteOff(usize),
    Hire(usize),
    Purchase(usize),
    ReplacePair(usize),
    Ioc(usize),
}

impl Endpoint {
    /// Endpoints whose indices refer to a fixed desk or workshop, even
    /// when other actors have multiple members in the same economy.
    pub fn singleton_service(self) -> bool {
        use Endpoint::*;

        match self {
            Borrow(_) | RepayAvailable(_) | Refinance(_) | Default(_) | Recover(_) | WriteOff(_) | Hire(_)
            | Purchase(_) => true,
            Enter(_) | Exit(_) | Replace(_) | ReplacePair(_) | Ioc(_) => false,
        }
    }

    pub fn index(self) -> usize {
        use Endpoint::*;

        match self {
            Enter(i) | Exit(i) | Replace(i) | Borrow(i) | RepayAvailable(i) | Refinance(i) | Default(i)
            | Recover(i) | WriteOff(i) | Hire(i) | Purchase(i) | ReplacePair(i) | Ioc(i) => i,
        }
    }
}
