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
    Actor(usize),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Source {
    /// Service and traffic counts across all lanes of a route template.
    Traffic(usize),
    Accepted(usize),
    Rejected(usize),
    Quantity(usize),
    Amount(usize),
    Balance(usize),
    State(usize),
    Supply(usize),
    Position(usize),
    Principal(usize),
    Sold(usize),
    Sales(usize),
    Volume(usize),
    Traded(usize),
    Paid(usize),
    Received(usize),
    Refusals(usize),
    Deliveries(usize),
    Observation {
        route: usize,
        field: usize,
    },
    /// One row per account with its physical owner and optional stable family key.
    Members {
        first: usize,
        count: usize,
    },
    /// A complete state template in a family, including a one-member roster.
    StateMembers {
        template: usize,
    },
    /// Exact frequency table of closing balances.
    Distribution {
        first: usize,
        count: usize,
    },
    /// Physical mandate range. Vacant mandates have no weight at the close.
    ActiveDistribution {
        first: usize,
        count: usize,
    },
}
