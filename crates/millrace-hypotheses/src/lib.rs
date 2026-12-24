//! Complete finite partitions of guarded threshold questions.
mod partition;
mod predicate;
mod search;
pub use partition::{DecisionCase, Region};
pub use predicate::{Observation, PremiseStatus, PremiseTerm, PremiseTest};
pub use search::{SearchBudget, SearchError, SubsetOutcome, SupportAnalysis, analyze_supports};
