use millrace_core::{ExpressionId, InputId, RootId};
use millrace_diagnostics::CompileError;
use millrace_model_ir::{InputIr, ModelIr};
use millrace_symbols::{AssumptionRef, InputBinding};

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
    expression: ExpressionId,
    input: InputId,
) -> Result<ResolvedInput, CompileError> {
    let declaration = model.inputs.get(&input).ok_or(CompileError::UnboundInput {
        root,
        expression,
        input,
    })?;
    let (binding, assumption) = match *declaration {
        InputIr::Direct(binding) => (binding, None),
        InputIr::Assumption(id) => {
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
