//! Infer types over immutable semantic IR and certify a selected set of outputs.

mod binary;
mod check;

pub use binary::binary_result_type;
pub use check::{ValidatedModelSelection, type_check_selection};
