//! Semantic model data. All frontends submit this representation for validation.

mod ledger;
mod model;
mod schedule;

pub use model::{CheckIr, InputIr, ModelIr};
pub use schedule::{DeliveryIr, InboxIr, OccurrenceIr, ScheduleIr};

pub use ledger::{AccountIr, AdvanceGuardIr, AdvanceIr, ClaimIr, LedgerIr, NoticeIr};

mod interface;

pub use interface::Premise;
pub use interface::{BoundModel, Computation, Condition, ModelUse};

pub mod data;
pub mod information;
pub mod study;

pub mod dynamics;
pub mod economy;

pub mod market;

pub mod network;

pub mod interventions;

pub mod series;
