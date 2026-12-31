use millrace_numerics::Rational;

use crate::{BytecodeOperand, BytecodeRegister};

/// Dense plan output position, distinct from its authored root identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BytecodeOutputSlot(pub usize);

/// Arithmetic preserves the input domain. Comparisons produce Booleans.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BytecodeBinary<T, Output = T> {
    pub destination: BytecodeRegister<Output>,
    pub left: BytecodeOperand<T>,
    pub right: BytecodeOperand<T>,
}

/// One instruction covers one block. The domain is fixed by the opcode.
/// Mixed products and integer divisions use exact promotion before the
/// rational operation. An integer floor is a copy.
///
/// A comparison cannot write a numeric register.
///
/// ```compile_fail,E0308
/// use millrace_bytecode::{BytecodeBinary, BytecodeInstruction, BytecodeOperand, BytecodeRegister};
/// let destination = BytecodeRegister::<i64>::vector(0);
/// let _ = BytecodeInstruction::GreaterInteger(BytecodeBinary {
///     destination,
///     left: BytecodeOperand::Constant(0),
///     right: BytecodeOperand::Constant(1),
/// });
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BytecodeInstruction {
    /// The indexed plan requirement supplies the comparison and provenance.
    RequireInteger(usize, BytecodeOperand<i64>, BytecodeOperand<i64>),
    RequireRational(usize, BytecodeOperand<Rational>, BytecodeOperand<Rational>),
    RequireBoolean(usize, BytecodeOperand<bool>, Option<BytecodeOperand<bool>>),
    AddInteger(BytecodeBinary<i64>),
    SubtractInteger(BytecodeBinary<i64>),
    MultiplyInteger(BytecodeBinary<i64>),
    MaxInteger(BytecodeBinary<i64>),
    GreaterInteger(BytecodeBinary<i64, bool>),
    AddRational(BytecodeBinary<Rational>),
    SubtractRational(BytecodeBinary<Rational>),
    MultiplyRational(BytecodeBinary<Rational>),
    DivideRational(BytecodeBinary<Rational>),
    MaxRational(BytecodeBinary<Rational>),
    GreaterRational(BytecodeBinary<Rational, bool>),
    IntegerToRational {
        destination: BytecodeRegister<Rational>,
        value: BytecodeOperand<i64>,
    },
    FloorRational {
        destination: BytecodeRegister<i64>,
        value: BytecodeOperand<Rational>,
    },
    // Both arms can populate the same vector under disjoint masks.
    CopyInteger {
        destination: BytecodeRegister<i64>,
        value: BytecodeOperand<i64>,
    },
    CopyRational {
        destination: BytecodeRegister<Rational>,
        value: BytecodeOperand<Rational>,
    },
    CopyBoolean {
        destination: BytecodeRegister<bool>,
        value: BytecodeOperand<bool>,
    },
    /// Save the parent mask and split it by the guard before entering the true arm.
    BeginIf(BytecodeOperand<bool>),
    /// Switch to the saved false lanes of the innermost open branch.
    Else,
    /// Restore the parent mask.
    EndIf,
    // Stores target provisional output buffers. No instruction commits effects.
    StoreInteger {
        output: BytecodeOutputSlot,
        value: BytecodeOperand<i64>,
    },
    StoreRational {
        output: BytecodeOutputSlot,
        value: BytecodeOperand<Rational>,
    },
    StoreBoolean {
        output: BytecodeOutputSlot,
        value: BytecodeOperand<bool>,
    },
}
