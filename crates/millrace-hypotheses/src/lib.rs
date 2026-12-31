//! Complete finite partitions of guarded threshold questions.
mod cursor;
mod outcome;
mod partition;
mod predicate;
mod search;
mod sparse;

pub use outcome::Outcome;
pub use partition::{DecisionCase, Region};
pub use predicate::{Observation, PremiseStatus, PremiseTerm, PremiseTest};
pub use search::{SearchBudget, SearchError, SubsetOutcome, SupportAnalysis, analyze_supports};
pub use search::{SupportWitnesses, minimal_witnesses};
pub use sparse::{CandidateSet, MinimalSearch, SupportBranch};

pub mod supports;

pub mod discovery;

pub mod grid;
