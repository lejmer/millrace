//! Localised presentation for the same immutable evidence in the CLI, editor and Rust API.
mod catalogue;
mod compile;
mod execution;
mod presentation;

pub use presentation::Label;

mod issue;

pub use catalogue::Locale;
pub use compile::{render_compile, render_constraint, render_premise};
pub use execution::{render_ledger, render_schedule};
pub use issue::render;
