//! Rust authoring API for the semantic model.

mod model;
mod schedule;

pub use model::{DuplicateExpression, DuplicateInput, DuplicateRoot, ModelBuilder};
pub use schedule::DuplicateEventDeclaration;
