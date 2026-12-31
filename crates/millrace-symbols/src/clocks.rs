//! Pinned grid schedules. A route is always a template address.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Clock {
    pub route: usize,
    pub source: Source,
    /// Repeating deterministic triggers share one cursor across a family.
    pub grouped: bool,
    pub budget: u64,
    pub stop_before: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Source {
    Periodic {
        first: u64,
        period: u64,
    },
    /// Civil dates or imported opportunities, in grid order.
    Listed(Vec<u64>),
    Hazard {
        kernel: usize,
        inputs: Vec<usize>,
        shared: Option<u64>,
        adapter: Option<Adapter>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Adapter {
    pub name: String,
    pub version: u32,
}

#[derive(Debug, Clone, Copy)]
pub enum Primitive {
    Open,
    Interval(f64, f64),
    Integer(i64, i64),
}

/// An innovation has a fixed support or receives its bounds from the caller.
#[derive(Clone, Copy, Debug)]
pub enum Draw {
    Fixed(Primitive),
    IntegerRange,
}

impl Draw {
    pub fn integer(self) -> bool {
        matches!(self, Self::Fixed(Primitive::Integer(..)) | Self::IntegerRange)
    }

    pub fn resolve(self, bounds: Option<(i64, i64)>) -> Option<Primitive> {
        match (self, bounds) {
            (Self::Fixed(primitive), None) => Some(primitive),
            (Self::IntegerRange, Some((low, high))) if low <= high => Some(Primitive::Integer(low, high)),
            _ => None,
        }
    }
}
