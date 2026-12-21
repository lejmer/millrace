//! Optional, conservative compile-time facts over a validated snapshot.

mod facts;

pub use facts::{ValueFact, ValueFactTable, analyze_values};
