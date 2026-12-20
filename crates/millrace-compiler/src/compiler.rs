use millrace_core::RootId;
use millrace_expressions::Expression;
use millrace_model::Model;
use millrace_plan::ExecutionPlan;

use crate::{CompileError, TypeMismatch};

/// Compile the selected result. Other roots may still be under construction.
pub fn compile(model: &Model, root: RootId) -> Result<ExecutionPlan, CompileError> {
    let expression = model
        .expression(root)
        .ok_or(CompileError::UnknownRoot(root))?;
    let resolve = |input| {
        model
            .input(input)
            .ok_or(CompileError::UnboundInput { root, input })
    };

    match *expression {
        Expression::Subtract { left, right } => {
            let left = resolve(left)?;
            let right = resolve(right)?;
            if left.quantity != right.quantity {
                return Err(CompileError::TypeMismatch(TypeMismatch {
                    root,
                    left,
                    right,
                }));
            }
            Ok(ExecutionPlan::subtract(
                root,
                left.id,
                right.id,
                left.quantity,
            ))
        }
    }
}
