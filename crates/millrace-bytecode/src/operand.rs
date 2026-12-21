use millrace_numerics::Rational;

use crate::{BytecodeRegister, BytecodeShape};

/// Dense position in the batch's distinct column views. Multiple plan
/// inputs may share this position. Fixed bindings consume no column.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BytecodeColumnSlot(pub u32);

/// An instruction reads the constant pool for its own domain. The index
/// is independent of the scalar register bank. Reading a scalar in a
/// vector operation broadcasts it over exactly the active lanes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BytecodeOperand<T> {
    Constant(u32),
    Column(BytecodeColumnSlot),
    Register(BytecodeRegister<T>),
}

impl<T> BytecodeOperand<T> {
    pub fn shape(&self) -> BytecodeShape {
        match self {
            Self::Constant(_) => BytecodeShape::Scalar,
            Self::Column(_) => BytecodeShape::Vector,
            Self::Register(register) => register.shape,
        }
    }
}

impl<T> From<BytecodeRegister<T>> for BytecodeOperand<T> {
    fn from(register: BytecodeRegister<T>) -> Self {
        Self::Register(register)
    }
}

/// Literal and fixed values in their declared numerical domains.
/// Typed pools keep a rational payload out of every instruction.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct BytecodeConstants {
    pub integers: Box<[i64]>,
    pub rationals: Box<[Rational]>,
    pub booleans: Box<[bool]>,
}

impl BytecodeConstants {
    pub fn allocated_bytes(&self) -> usize {
        size_of_val(self.integers.as_ref())
            + size_of_val(self.rationals.as_ref())
            + size_of_val(self.booleans.as_ref())
    }
}
