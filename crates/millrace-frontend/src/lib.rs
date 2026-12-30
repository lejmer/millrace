//! Text-facing snapshots and presentation services.
pub mod comparison;
pub mod dynamics;
pub mod imports;
mod snapshot;

pub use snapshot::{Workspace, bind_model};

mod format;

pub use format::format_tree;

mod package;
mod procedure;

pub use procedure::{evaluate as evaluate_constant, failure as procedure_failure};

pub use procedure::{CheckedModule, Evaluation, Procedures, warnings};
pub use snapshot::BoundStudy;

mod generate;
pub mod navigation;

pub use generate::{Generated, Origin};

pub mod research;
