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
    pub account: u32,
    pub active: bool,
    /// Dedicated bid and ask, in that order. Never shared with direct orders.
    pub tickets: Option<[u32; 2]>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreditDesk {
    pub lender: u32,
    pub borrower: u32,
    pub ceiling: i64,
    pub capacity: u32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workshop {
    pub producer: u32,
    pub position: u32,
    pub worker: u32,
    pub wage: i64,
    pub product: i64,
    pub price: i64,
    pub period: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrderBook {
    pub venue: u32,
    pub lottery: u64,
    pub tape: Vec<(u32, u64)>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Endpoint {
    Enter(u32),
    Exit(u32),
    Replace(u32),
    Borrow(u32),
    RepayAvailable(u32),
    Refinance(u32),
    Default(u32),
    Recover(u32),
    WriteOff(u32),
    Hire(u32),
    Purchase(u32),
    ReplacePair(u32),
    Ioc(u32),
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

    pub fn index(self) -> u32 {
        use Endpoint::*;

        match self {
            Enter(i) | Exit(i) | Replace(i) | Borrow(i) | RepayAvailable(i) | Refinance(i) | Default(i)
            | Recover(i) | WriteOff(i) | Hire(i) | Purchase(i) | ReplacePair(i) | Ioc(i) => i,
        }
    }
}
