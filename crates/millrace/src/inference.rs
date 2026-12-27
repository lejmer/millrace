//! Research services outside simulation workers.
pub use millrace_assumption_ir::register::{Content, Context, Rule};
pub use millrace_assumption_resolver::register::{Conflict, Register};
pub use millrace_assumption_solver::finite::{Evaluation, Quantifier, Verdict};
pub use millrace_experiments::{empirical, interventions};
pub use millrace_hypotheses::discovery;
pub use millrace_hypotheses::supports::{Partition, Proof, Search};
pub use millrace_numerics::statistics;
pub use millrace_symbolic_analysis::sensitivity;

pub use millrace_hypotheses::grid::{Axis, Cut, Grid};
pub use millrace_symbols::Type;

pub use millrace_studies::discover_grid;
