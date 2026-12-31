//! Immutable projected observations. Readers own I/O, studies own access
//! policies and workers own cursors. No file or model handles cross here.
mod column;
mod identity;
mod snapshot;
mod view;

pub use column::{CategoryCodes, Column, Values};
pub use identity::{Member, Namespace, Registry};
pub use millrace_symbols::dynamics::Time;
pub use snapshot::{Error, Fact, Key, Snapshot, Source};
pub use view::{Access, Observation, ScanHint, View};
