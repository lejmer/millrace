//! Structural types and binding symbols shared by every frontend and backend.

mod binding;
mod event;
mod quantity;

pub use binding::{AssumptionRef, BindingSource, InputAccess, InputBinding, InputDomainError, ScalarValue};
pub use event::{EventPayload, EventType, InboxPolicy, LogicalInstant, ObservationSource};
pub use quantity::{Currency, NumberDomain, QuantityType, Unit, ValueType};

mod measure;

mod encoding;

pub use encoding::Encoding;
pub use measure::{
    AffinePoint, Axis, Basis, CoordinateSpace, Domain, Enumeration, Inputs, Measure, Schema, Type, Variant,
};
pub use millrace_rational::Rational as UnitPower;

mod scope;

pub use scope::{LexicalScope, LocalScope, LocalSymbol};
pub use scope::{MemberScope, ModuleScopes, Parameters, Scope, Symbol, TypeInstances};

pub mod dynamics;
pub mod known;
pub mod time;

pub mod institutions;
pub mod market;

mod payload;

pub mod network;

pub mod clocks;
