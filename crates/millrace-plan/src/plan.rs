use millrace_core::{InputId, QuantityType, RootId};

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
    /// One shared quantity fixes both operands and the result to the same type.
    /// Slots follow first use, independent of input declaration order.
    pub fn subtract(root: RootId, left: InputId, right: InputId, quantity: QuantityType) -> Self {
        let (inputs, right_slot): (Box<[InputId]>, InputSlot) = if left == right {
            (Box::new([left]), InputSlot(0))
        } else {
            (Box::new([left, right]), InputSlot(1))
        };
        Self {
            root,
            inputs,
            operation: Operation::Subtract {
                left: InputSlot(0),
                right: right_slot,
                quantity,
            },
        }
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
