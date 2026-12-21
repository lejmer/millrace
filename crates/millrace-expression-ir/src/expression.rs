use millrace_core::{ExpressionId, InputId, OperationId};
use millrace_symbols::QuantityType;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BinaryOperator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Max,
    Greater,
}

/// Named expressions form a graph. A reference never embeds a copy of its subtree.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OperandIr {
    Input(InputId),
    Expression(ExpressionId),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExpressionIr {
    Zero(QuantityType),
    One,
    Binary {
        op: BinaryOperator,
        left: OperandIr,
        right: OperandIr,
    },
    Floor(OperandIr),
    If {
        guard: OperandIr,
        when_true: OperandIr,
        when_false: OperandIr,
    },
    Custom {
        id: OperationId,
        version: u32,
        argument: OperandIr,
    },
}

impl ExpressionIr {
    pub fn binary(op: BinaryOperator, left: OperandIr, right: OperandIr) -> Self {
        Self::Binary { op, left, right }
    }

    /// The order also determines first use and diagnostic order.
    #[inline]
    pub fn operands(self) -> impl DoubleEndedIterator<Item = OperandIr> {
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
