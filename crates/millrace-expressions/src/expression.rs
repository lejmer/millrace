use millrace_core::{InputId, OperationId, QuantityType, RootId};

use crate::BinaryOp;

/// Named expressions form a graph. A reference never embeds a copy of its subtree.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operand {
    Input(InputId),
    Result(RootId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Expression {
    Zero(QuantityType),
    One,
    Binary {
        op: BinaryOp,
        left: Operand,
        right: Operand,
    },
    Floor(Operand),
    If {
        guard: Operand,
        when_true: Operand,
        when_false: Operand,
    },
    Custom {
        id: OperationId,
        version: u32,
        argument: Operand,
    },
}

impl Expression {
    pub fn binary(op: BinaryOp, left: Operand, right: Operand) -> Self {
        Self::Binary { op, left, right }
    }

    /// The order also determines first use and diagnostic order.
    pub fn operands(self) -> impl DoubleEndedIterator<Item = Operand> {
        match self {
            Self::Zero(_) | Self::One => [None; 3],
            Self::Binary { left, right, .. } => [Some(left), Some(right), None],
            Self::If {
                guard,
                when_true,
                when_false,
            } => [Some(guard), Some(when_true), Some(when_false)],
            Self::Floor(value)
            | Self::Custom {
                argument: value, ..
            } => [Some(value), None, None],
        }
        .into_iter()
        .flatten()
    }
}
