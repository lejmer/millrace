//! Institutional operations. Scalar programs use the ordinary typed routine IR.
use millrace_symbols::dynamics::{Kind, Value};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ReadIr {
    Inventory(usize),
    Available(usize),
    Outstanding(usize),
    Solution {
        problem: usize,
        variable: usize,
    },
    Literal(Value),
    Field(usize),
    State(usize),
    Balance(usize),
    Process(usize),
    Draw(usize),
    Visible {
        route: usize,
        field: usize,
    },
    Present(usize),
    Absent(usize),
    Sample {
        route: usize,
        field: usize,
    },
    Accumulate {
        route: usize,
        field: usize,
        ticks: u64,
        include_start: bool,
        include_end: bool,
    },
    Result(usize),
    Generation(usize),
    Principal(usize),
    Sold(usize),
    Volume(usize),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallIr {
    pub kernel: usize,
    pub inputs: Vec<(Kind, Option<ReadIr>)>,
    pub outputs: Vec<Kind>,
    /// Suffix of the returned values passed back as postcondition ports.
    #[serde(default)]
    pub captured: usize,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Posting {
    Payment,
    Advance(usize),
    Settle(usize),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum EffectIr {
    Market(crate::market::MarketOpIr),
    Next {
        slot: usize,
        value: ReadIr,
    },
    Check(ReadIr),
    Require(ReadIr),
    Record(ReadIr),
    Transfer {
        from: ReadIr,
        to: ReadIr,
        amount: ReadIr,
        posting: Posting,
        priority: Option<usize>,
        notice: Option<(usize, u64)>,
    },
    Send {
        route: usize,
        delay: u64,
        fields: Vec<ReadIr>,
    },
    Cancel(u64),
    Rate {
        process: usize,
        value: ReadIr,
    },
    Intensity {
        process: usize,
        value: ReadIr,
    },
    /// Update the observed level through the inclusive handoff tick.
    Observe {
        process: usize,
        value: ReadIr,
        through: u64,
    },
    Jump {
        process: usize,
        value: ReadIr,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionIr {
    /// Disambiguate parallel causal edges to the same destination.
    #[serde(default)]
    pub key: u64,
    pub when: Option<ReadIr>,
    pub effect: EffectIr,
}

impl From<EffectIr> for ActionIr {
    fn from(effect: EffectIr) -> Self {
        Self { key: 0, when: None, effect }
    }
}
