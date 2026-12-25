//! Immutable UTF-8 source snapshots. All offsets are bytes.
mod span;

pub use span::{SourceFile, SourceRevision, SourceSpan};

mod snapshot;

pub use snapshot::{Encoding, Position, SourceError, SourceSnapshot};
