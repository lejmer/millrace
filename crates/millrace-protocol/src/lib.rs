//! Versioned projections of committed decisions. No transport or VM dependency.
mod comparison;
mod decision;
mod json;
mod projection;
mod research;
pub use research::{Audience, RESEARCH_VERSION, ResearchPair, ResearchRecord, ResearchScope};

pub use comparison::{ComparisonError, DecisionComparison, Observable, PremiseValue};
pub use decision::{Decision, InputRead, OutputValue, RealisedOperation, StepValue};
pub use millrace_expression_evaluator::ReplayError;
pub use projection::{
    OutputColumn, ProjectionError, RESULT_VERSION, ResultProjection, project_results,
};
