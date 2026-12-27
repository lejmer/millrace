//! Requests over committed economic facts. They never introduce a clock.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeriesIr {
    pub period: u64,
    pub arm: String,
    pub requests: Vec<Request>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub name: String,
    pub source: Source,
    #[serde(default)]
    pub audience: Audience,
    /// Optional assertion, independently checked against the selected physical use.
    #[serde(default)]
    pub expected: Option<millrace_symbols::dynamics::Kind>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Audience {
    #[default]
    Owner,
    Research,
    Actor(u32),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Source {
    /// Service and traffic counts across all lanes of a route template.
    Traffic(u32),
    Accepted(u32),
    Rejected(u32),
    Quantity(u32),
    Amount(u32),
    Balance(u32),
    State(u32),
    Supply(u32),
    Position(u32),
    Principal(u32),
    Sold(u32),
    Sales(u32),
    Volume(u32),
    Traded(u32),
    Paid(u32),
    Received(u32),
    Refusals(u32),
    Deliveries(u32),
    Observation {
        route: u32,
        field: u32,
    },
    /// One row per account with its physical owner and optional stable family key.
    Members {
        first: u32,
        count: u32,
    },
    /// A complete state template in a family, including a one-member roster.
    StateMembers {
        template: u32,
    },
    /// Exact frequency table of closing balances.
    Distribution {
        first: u32,
        count: u32,
    },
    /// Physical mandate range. Vacant mandates have no weight at the close.
    ActiveDistribution {
        first: u32,
        count: u32,
    },
}
