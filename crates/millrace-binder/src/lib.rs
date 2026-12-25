//! Resolve revisioned source occurrences and construct shared semantic IR.
mod index;
mod scalar;
pub use index::{Index, Scope, Symbol};
pub use scalar::{BoundModel, bind_model};
mod types;
pub use scalar::{Condition, parse_number};
pub use types::{Parameters, Types};
