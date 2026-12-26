//! Declarations and revision metadata for model premises.

mod catalogue;
mod constraint;

pub use constraint::{
    Comparison, ConstraintIr, ConstraintRole, ConstraintUseIr, ConstraintUses, DuplicateConstraintUse, PredicateIr,
};

pub use catalogue::{AssumptionCatalogue, AssumptionCategory, AssumptionContentIr, AssumptionIr, DuplicateAssumption};

pub mod register;
