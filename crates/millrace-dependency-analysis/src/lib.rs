//! Select reachable definitions and order them without rewriting the model.

mod graph;

pub use graph::{
    ExpressionDefinition, ExpressionDependencyGraph, FirstInputUse, collect_expression_dependencies,
};
