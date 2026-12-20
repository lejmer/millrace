use std::error::Error;
use std::fmt;

use crate::{InputId, QuantityType, RootId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Input {
    pub id: InputId,
    pub quantity: QuantityType,
}

/// Dense index into the originating plan's input table.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InputSlot(usize);

impl InputSlot {
    pub fn index(self) -> usize {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    /// Both operands and the result have the same quantity type.
    Subtract {
        left: InputSlot,
        right: InputSlot,
        quantity: QuantityType,
    },
}

/// A single result. Stable source identities live outside the operation.
#[derive(Debug, Eq, PartialEq)]
pub struct ExecutionPlan {
    root: RootId,
    inputs: Box<[InputId]>,
    operation: Operation,
}

impl ExecutionPlan {
    /// Assign slots in first-use order, independent of declaration order.
    pub fn try_subtract(root: RootId, left: Input, right: Input) -> Result<Self, TypeMismatch> {
        if left.quantity != right.quantity {
            return Err(TypeMismatch { root, left, right });
        }

        let inputs: Box<[InputId]> = if left.id == right.id {
            Box::new([left.id])
        } else {
            Box::new([left.id, right.id])
        };
        let operation = Operation::Subtract {
            left: InputSlot(0),
            right: InputSlot(inputs.len() - 1),
            quantity: left.quantity,
        };
        Ok(Self {
            root,
            inputs,
            operation,
        })
    }

    pub fn root(&self) -> RootId {
        self.root
    }

    pub fn inputs(&self) -> &[InputId] {
        &self.inputs
    }

    pub fn operation(&self) -> Operation {
        self.operation
    }
}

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
