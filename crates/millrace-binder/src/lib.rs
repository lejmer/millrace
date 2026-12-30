//! Resolve revisioned source occurrences and construct shared semantic IR.
mod index;
mod samples;
mod scalar;
mod text;

pub use index::Index;
pub use scalar::{BoundModel, bind_model, model_member_types};

mod types;

pub use scalar::Condition;
pub use types::Types;

pub mod data;
pub mod routine;
pub mod study;

pub mod deployment;
pub mod series;
