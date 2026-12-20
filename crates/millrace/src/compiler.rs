use std::error::Error;
use std::fmt;

use crate::model::Expression;
use crate::{ExecutionPlan, Input, InputId, Model, RootId, TypeMismatch};

impl Model {
    pub fn compile(&self) -> Result<ExecutionPlan, CompileError> {
        match self.expression {
            Expression::Subtract { left, right } => {
                let left = self.resolve(left)?;
                let right = self.resolve(right)?;
                ExecutionPlan::try_subtract(self.root, left, right)
                    .map_err(CompileError::TypeMismatch)
            }
        }
    }

    fn resolve(&self, id: InputId) -> Result<Input, CompileError> {
        let quantity = self.inputs.get(&id).ok_or(CompileError::UnboundInput {
            root: self.root,
            input: id,
        })?;
        Ok(Input {
            id,
            quantity: *quantity,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompileError {
    UnboundInput { root: RootId, input: InputId },
    TypeMismatch(TypeMismatch),
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnboundInput { root, input } => {
                write!(f, "{root:?} references unbound {input:?}")
            }
            Self::TypeMismatch(error) => error.fmt(f),
        }
    }
}

impl Error for CompileError {}
