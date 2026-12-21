//! Structural types and binding symbols shared by every frontend and backend.

mod binding;
mod quantity;

pub use binding::{Access, AssumptionRef, Binding, DomainError, Scalar, Source};
pub use quantity::{Currency, NumberDomain, QuantityType, Unit, ValueType};
