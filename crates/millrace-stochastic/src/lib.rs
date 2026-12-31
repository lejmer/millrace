//! Randomness is addressed by semantic occurrence, never by evaluation order.
mod count;
mod driver;
mod path;
mod process;

pub use driver::{Address, RandomError, Stream, sample, validate, validate_uniform};
pub use path::{Increment, Path};
pub use process::{CustomLaw, HistoryPoint, Interpretation, Trial, validate_process};
