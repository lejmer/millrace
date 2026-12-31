//! Pure responses at a named economic boundary. Integer arguments and
//! results are measured in the storage units declared by the definition.
use crate::dynamics::ReadIr;
use millrace_symbols::{dynamics::Value, network::Origin};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Band {
    pub key: u64,
    pub minimum: i64,
    pub units: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Response {
    Pass,
    Production {
        units_per_input: i64,
    },
    Lots {
        units_per_lot: i64,
    },
    Threshold {
        minimum: i64,
        below: Value,
        otherwise: Value,
    },
    Population(Vec<Band>),
    Constant(Value),
    Lottery {
        probability: f64,
        success: Value,
        failure: Value,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub trigger: usize,
    pub argument: ReadIr,
    pub driver: Option<usize>,
    pub origin: Origin,
}
