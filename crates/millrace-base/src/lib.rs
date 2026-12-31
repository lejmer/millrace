//! General-purpose primitives shared by the compiler and textual frontend.
mod cancellation;
mod directory;

pub use cancellation::{Cancellation, Cancelled};
pub use directory::Directory;

mod radix;

pub use radix::Radix;

mod ordered;

pub use ordered::Ordered;

/// Grow a worker's stack on demand at recursive descent boundaries.
/// Both sizes govern allocation granularity only. Each new segment can
/// itself grow, regardless of the nesting depth of the source.
#[inline]
pub fn on_stack<T>(work: impl FnOnce() -> T) -> T {
    stacker::maybe_grow(128 * 1024, 1024 * 1024, work)
}
