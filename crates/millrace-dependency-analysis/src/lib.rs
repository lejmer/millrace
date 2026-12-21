//! Select reachable definitions and order them without rewriting the model.

mod graph;

pub use graph::{Definition, Dependencies, InputUse, dependencies};
