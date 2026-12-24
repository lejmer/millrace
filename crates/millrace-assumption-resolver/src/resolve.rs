use millrace_assumption_ir::{AssumptionContentIr, ConstraintIr, ConstraintUseIr};
use millrace_core::{InputId, RootId};
use millrace_diagnostics::{CompileError, ConstraintError, InputSite, PremiseError};
use millrace_expression_ir::OperandIr;
use millrace_model_ir::{InputIr, ModelIr};
use millrace_symbols::{AssumptionRef, BindingSource, InputBinding, ScalarValue};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResolvedInput {
    pub id: InputId,
    pub binding: InputBinding,
    pub assumption: Option<AssumptionRef>,
}

#[inline]
pub fn resolve_input(
    model: &ModelIr,
    root: RootId,
    site: InputSite,
    input: InputId,
) -> Result<ResolvedInput, CompileError> {
    let declaration =
        model
            .inputs
            .get(&input)
            .ok_or(CompileError::UnboundInput { root, site, input })?;
    let (binding, assumption) = match *declaration {
        InputIr::Direct(binding) => (binding, None),
        InputIr::Assumption(reference) => {
            let fail = |reason| CompileError::InvalidPremise {
                root,
                site,
                input,
                reference,
                reason,
            };
            let AssumptionContentIr::Binding(binding) =
                resolve_premise(model, reference).map_err(fail)?
            else {
                return Err(fail(PremiseError::ExpectedBinding));
            };
            (*binding, Some(reference))
        }
    };
    Ok(ResolvedInput {
        id: input,
        binding,
        assumption,
    })
}

fn resolve_premise(
    model: &ModelIr,
    reference: AssumptionRef,
) -> Result<&AssumptionContentIr, PremiseError> {
    let declaration = model
        .assumptions
        .get(reference.id)
        .ok_or(PremiseError::Missing)?;
    if declaration.reference.revision != reference.revision {
        return Err(PremiseError::Stale {
            available: declaration.reference.revision,
        });
    }
    Ok(&declaration.content)
}

#[derive(Clone, Copy, Debug)]
pub struct ResolvedConstraint<'a> {
    pub usage: ConstraintUseIr,
    pub declaration: &'a ConstraintIr,
}

pub fn resolve_constraint(
    model: &ModelIr,
    usage: ConstraintUseIr,
) -> Result<ResolvedConstraint<'_>, CompileError> {
    let fail = |reason| CompileError::Constraint {
        root: usage.root,
        reference: usage.reference,
        reason: ConstraintError::Premise(reason),
    };
    let AssumptionContentIr::Constraint(declaration) =
        resolve_premise(model, usage.reference).map_err(fail)?
    else {
        return Err(fail(PremiseError::ExpectedConstraint));
    };
    Ok(ResolvedConstraint { usage, declaration })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Applicability {
    Active,
    Inactive,
    Guarded(OperandIr),
}

impl ResolvedConstraint<'_> {
    /// Resolve scope from independent sources after checking the guard type.
    pub fn applicability(&self, source: impl FnOnce(InputId) -> BindingSource) -> Applicability {
        let Some(guard) = self.declaration.guard else {
            return Applicability::Active;
        };
        if let OperandIr::Input(id) = guard
            && let BindingSource::Fixed(ScalarValue::Boolean(active)) = source(id)
        {
            if active {
                return Applicability::Active;
            }
            return Applicability::Inactive;
        }
        Applicability::Guarded(guard)
    }
}
