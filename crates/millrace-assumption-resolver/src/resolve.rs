use millrace_core::{ExpressionId, InputId, RootId};
use millrace_diagnostics::CompileError;
use millrace_model_ir::{Input, ModelIr};
use millrace_symbols::{AssumptionRef, Binding};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResolvedInput {
    pub id: InputId,
    pub binding: Binding,
    pub assumption: Option<AssumptionRef>,
}

#[inline]
pub fn resolve(
    model: &ModelIr,
    root: RootId,
    expression: ExpressionId,
    input: InputId,
) -> Result<ResolvedInput, CompileError> {
    let declaration = model.inputs.get(&input).ok_or(CompileError::UnboundInput {
        root,
        expression,
        input,
    })?;
    let (binding, assumption) = match *declaration {
        Input::Direct(binding) => (binding, None),
        Input::Assumption(id) => {
            let premise = model
                .assumptions
                .get(id)
                .ok_or(CompileError::UnknownAssumption {
                    root,
                    expression,
                    input,
                    id,
                })?;
            (premise.binding, Some(premise.reference))
        }
    };
    Ok(ResolvedInput {
        id: input,
        binding,
        assumption,
    })
}
