use std::error::Error;
use std::fmt;

use millrace_core::{InputId, RootId};
use millrace_model::Input;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompileError {
    UnknownRoot(RootId),
    UnboundInput { root: RootId, input: InputId },
    TypeMismatch(TypeMismatch),
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownRoot(root) => write!(f, "unknown result {root:?}"),
            Self::UnboundInput { root, input } => {
                write!(f, "{root:?} references unbound {input:?}")
            }
            Self::TypeMismatch(error) => error.fmt(f),
        }
    }
}

impl Error for CompileError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TypeMismatch {
    pub root: RootId,
    pub left: Input,
    pub right: Input,
}

impl fmt::Display for TypeMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?} cannot subtract {:?} ({:?}) from {:?} ({:?})",
            self.root, self.right.id, self.right.quantity, self.left.id, self.left.quantity
        )
    }
}

impl Error for TypeMismatch {}
