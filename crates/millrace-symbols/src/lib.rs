//! Structural types and binding symbols shared by every frontend and backend.

mod binding;
mod quantity;

pub use binding::{
    AssumptionRef, BindingSource, InputAccess, InputBinding, InputDomainError, ScalarValue,
};
pub use quantity::{Currency, NumberDomain, QuantityType, Unit, ValueType};
