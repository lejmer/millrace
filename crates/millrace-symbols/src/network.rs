//! Public economic port contracts. Keys persist across plans. Indices do not.
use crate::dynamics::Kind;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Channel {
    Signal,
    Event,
    Request,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Multiplicity {
    One,
    Optional,
    Collect,
    Sum,
}

impl Multiplicity {
    pub fn accepts(self, producers: usize) -> bool {
        match self {
            Self::One => producers == 1,
            Self::Optional => producers <= 1,
            Self::Collect | Self::Sum => true,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Port {
    pub kind: Kind,
    pub channel: Channel,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub port: Port,
    pub mode: Multiplicity,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub port: Port,
    pub argument: Kind,
    pub delay: u64,
    pub policy: usize,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub key: u64,
    pub input: Option<Input>,
    pub output: Option<Output>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subsystem {
    pub key: u64,
    pub parent: Option<usize>,
}

/// Each role belongs to one economic entity and one subsystem. Use
/// additional roles for independent interfaces of the same entity.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Role {
    pub key: u64,
    pub definition: usize,
    pub entity: usize,
    pub subsystem: usize,
    pub inbox: Option<usize>,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub key: u64,
    pub from: usize,
    pub to: usize,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Origin {
    Endogenous,
    External {
        source: u64,
    },
    Replay {
        series: u64,
        vintage: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    Enter(u64),
    Retire(u64),
    Connect(u64),
    Disconnect(u64),
}
