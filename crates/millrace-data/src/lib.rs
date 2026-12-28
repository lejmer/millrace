//! Immutable projected observations. Readers own I/O, studies own access
//! policies and workers own cursors. No file or model handles cross here.
mod column;
mod snapshot;
mod view;

pub use column::{Column, Values};
pub use millrace_symbols::dynamics::Time;
pub use snapshot::{Error, Fact, Key, Snapshot, Source};
pub use view::{Access, Observation, ScanHint, View};
