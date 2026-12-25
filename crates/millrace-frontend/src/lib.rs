//! Text-facing snapshots and presentation services.
mod snapshot;
pub use snapshot::Workspace;
mod format;
pub use format::format_tree;
mod package;
