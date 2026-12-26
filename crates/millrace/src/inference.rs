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

/// Compile the named Boolean output once. Derive potential sufficient
/// conjunctions from the actual checked model, including its contracts.
pub fn discover_grid(
    model: &crate::BoundModel,
    output: crate::RootId,
    grid: &Grid,
    backend: &dyn crate::Backend,
    site: crate::SourceSpan,
    token: &dyn millrace_base::Cancellation,
) -> Result<Option<Search>, millrace_diagnostics::Issue> {
    use crate::{Cell, ModelProgram};
    use millrace_diagnostics::{Issue, IssueKind};
    use std::collections::BTreeMap;

    let invalid = || Issue::new(site, IssueKind::TypeMismatch);

    if !model.outputs.values().any(|(id, ty)| *id == output && *ty == Type::Bool) {
        return Err(invalid());
    }

    let ports: BTreeMap<_, _> = model.ports.values().map(|(i, t)| (*i, t)).collect();
    let mut inputs = BTreeMap::new();

    for axis in grid.axes() {
        let ty = ports.get(&axis.input).ok_or_else(invalid)?;

        if !millrace_type_checker::assignable(ty, &axis.ty) || ty.domain() != axis.ty.domain() {
            return Err(Issue::new(
                model.port_sites.get(&axis.input).copied().unwrap_or(site),
                IssueKind::TypeMismatch,
            ));
        }

        if axis.levels.len() == 1 {
            inputs.insert(axis.input, Cell::Int(axis.levels[0]));
        }
    }

    let program = ModelProgram::compile(model, &[output], site)?;
    let activation = program.prepare_with_fixed(backend, &inputs)?;
    let mut worker = activation.worker();

    let result = grid.search(|values| {
        if token.cancelled() {
            return Err(None);
        }

        for (axis, &value) in grid.axes().iter().zip(values) {
            inputs.insert(axis.input, Cell::Int(value));
        }

        match worker.evaluate(&inputs).map_err(Some)?.get(&output) {
            Some(Cell::Bool(value)) => Ok(*value),
            _ => Err(Some(invalid())),
        }
    });

    result.map(Some).or_else(|e| e.map_or(Ok(None), Err))
}
