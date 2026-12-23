//! Infer types over immutable semantic IR and certify a selected set of outputs.

mod binary;
mod check;
mod schedule;

pub use binary::binary_result_type;
pub use check::{ValidatedModelSelection, type_check_selection};
pub use schedule::{ResolvedDelivery, ValidatedSchedule, validate_schedule};
