//! Owned typed columns and narrow, call-scoped backend views.

mod column;
mod population;
mod results;

pub use column::ColumnData;
pub use population::{InputSnapshot, Population, PopulationError};
pub use results::ResultBuffer;

// The views borrow a different set of slices on every call. Clear them
// before changing the lifetime. The pinned toolchain collects this same
// layout in place. The allocation probe guards that optimisation.
fn empty_views<T, U>(mut views: Vec<T>) -> Vec<U> {
    views.clear();
    views
        .into_iter()
        .map(|_| unreachable!("cleared views"))
        .collect()
}
