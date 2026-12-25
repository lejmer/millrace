//! Independent checks for hypotheses suggested by a specialised plan.
use crate::{AffineBound, BindingSource, InputId, ModelIr, ScalarValue, validate_outputs};
pub use millrace_optimizer::{
    AffineProposal, Observation, VerifiedRewrite, fuse_repeated_steps, propose_affine,
    verify_rewrite,
};
use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Eq)]
pub enum Validation {
    /// Equality is conditional on successful evaluation at these bindings.
    Confirmed(AffineBound),
    Different(AffineBound),
    Open,
}
pub fn revalidate(
    model: &ModelIr,
    proposal: &AffineProposal<'_>,
    background: &BTreeMap<InputId, ScalarValue>,
) -> Validation {
    let Ok(selected) = validate_outputs(model, &[proposal.root]) else {
        return Validation::Open;
    };
    let mut assignments = Vec::new();
    for input in selected.resolved_inputs() {
        if let BindingSource::Column(col) = input.binding.source
            && input.id != proposal.variable
        {
            let Some(&v) = background.get(&input.id) else {
                return Validation::Open;
            };
            assignments.push((col, v))
        }
    }
    match millrace_symbolic_analysis::derive_affine(
        &selected,
        proposal.root,
        proposal.variable,
        &assignments,
    ) {
        Ok(Some(value))
            if value.offset == proposal.offset && value.coefficient == proposal.coefficient =>
        {
            Validation::Confirmed(value)
        }
        Ok(Some(value)) => Validation::Different(value),
        _ => Validation::Open,
    }
}
