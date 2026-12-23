//! Semantic model data. All frontends submit this representation for validation.

mod model;
mod schedule;

pub use model::{InputIr, ModelIr};
pub use schedule::{DeliveryIr, InboxIr, OccurrenceIr, ScheduleIr};
