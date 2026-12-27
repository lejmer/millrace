//! Versioned projections of committed decisions. No transport or VM dependency.
mod comparison;
mod decision;
pub mod host;
mod json;
mod projection;
mod research;
pub mod study;
pub mod workflow;

pub use research::{
    Audience, RESEARCH_VERSION, ResearchCapture, ResearchEnvelope, ResearchPair, ResearchRecord, ResearchScope,
    ResearchSession,
};

pub use comparison::{ComparisonError, ComparisonScratch, DecisionComparison, Observable, PremiseValue};
pub use decision::{Decision, InputRead, OutputValue, RealisedOperation, StepValue};
pub use millrace_expression_evaluator::ReplayError;
pub use projection::{OutputColumn, ProjectionError, RESULT_VERSION, ResultProjection, project_results};

pub mod schema;
