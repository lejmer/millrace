//! Institutional operations. Scalar programs use the ordinary typed routine IR.
use millrace_symbols::dynamics::{Kind, Value};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ReadIr {
    Inventory(u32),
    Available(u32),
    Outstanding(u32),
    Solution {
        problem: u32,
        variable: u32,
    },
    Literal(Value),
    Field(u32),
    State(u32),
    Balance(u32),
    Process(u32),
    Draw(u32),
    Visible {
        route: u32,
        field: u32,
    },
    Present(u32),
    Absent(u32),
    Sample {
        route: u32,
        field: u32,
    },
    Accumulate {
        route: u32,
        field: u32,
        ticks: u64,
        include_start: bool,
        include_end: bool,
    },
    Result(u32),
    Generation(u32),
    Principal(u32),
    Sold(u32),
    Volume(u32),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallIr {
    pub kernel: u32,
    pub inputs: Vec<(Kind, Option<ReadIr>)>,
    pub outputs: Vec<Kind>,
    /// Suffix of the returned values passed back as postcondition ports.
    #[serde(default)]
    pub captured: usize,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Posting {
    Payment,
    Advance(u32),
    Settle(u32),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum EffectIr {
    Market(crate::market::MarketOpIr),
    Next {
        slot: u32,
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
        priority: Option<u32>,
        notice: Option<(u32, u64)>,
    },
    Send {
        route: u32,
        delay: u64,
        fields: Vec<ReadIr>,
    },
    Cancel(u64),
    Rate {
        process: u32,
        value: ReadIr,
    },
    Intensity {
        process: u32,
        value: ReadIr,
    },
    /// Update the observed level through the inclusive handoff tick.
    Observe {
        process: u32,
        value: ReadIr,
        through: u64,
    },
    Jump {
        process: u32,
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
