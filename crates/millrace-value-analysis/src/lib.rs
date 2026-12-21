//! Optional, conservative compile-time facts over a validated snapshot.

mod facts;

pub use facts::{Knowledge, ValueFacts, analyze_values};
