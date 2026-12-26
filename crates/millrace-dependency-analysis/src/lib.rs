//! Select reachable definitions and order them without rewriting the model.

mod graph;

pub use graph::{
    ConstraintDependencies, ExpressionDefinition, ExpressionDependencyGraph, FirstInputUse,
    collect_constraint_dependencies, collect_deferred_dependencies, collect_expression_dependencies,
};

mod constants;

pub use constants::visit_definitions;

pub mod coefficient;
