//! Infer types over immutable semantic IR and certify a selected set of outputs.

mod advance;
mod binary;
mod scalar_plan;

pub use scalar_plan::check_scalar_steps;

mod check;
mod constraint;
mod ledger;
mod observation;
mod schedule;

pub use binary::binary_result_type;
pub use check::{ValidatedModelSelection, type_check_selection};
pub use constraint::{TypedConstraintSelection, analyze_constraints};
pub use millrace_assumption_resolver::{Applicability, ResolvedConstraint, ResolvedInput};
pub use millrace_assumption_solver::{RequirementResolution, ResolvedRequirement};
pub use observation::{ResolvedCheck, ResolvedRead};
pub use schedule::{ResolvedDelivery, ValidatedSchedule, validate_schedule};

pub use ledger::{ResolvedRequest, ValidatedSettlement, validate_settlement};

mod measure;

pub use measure::{assignable, common_domain, compatible_axis, infer_measure, infer_unit, scalar_result};

pub mod intrinsic;
pub mod projection;
pub mod routine;

pub mod dynamics;
pub mod economy;

mod market;

mod network;

pub mod series;
