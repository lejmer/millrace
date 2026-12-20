//! Shared stable identities and quantity types.

mod identity;
mod quantity;

pub use identity::{InputId, InstrumentId, RootId};
pub use quantity::{Currency, NumberDomain, QuantityType, Unit};
