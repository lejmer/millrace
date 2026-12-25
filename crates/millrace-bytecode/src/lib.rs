//! Typed, unverified bytecode for a single execution plan.
//!
//! Instructions and their source map are immutable. Instruction selection,
//! register allocation, verification and execution belong to separate crates.

mod instruction;
mod operand;
mod program;
mod register;

pub use instruction::{BytecodeBinary, BytecodeInstruction, BytecodeOutputSlot};
pub use operand::{BytecodeColumnSlot, BytecodeConstants, BytecodeOperand};
pub use program::{BytecodeProgram, BytecodeProgramError, BytecodeSource};
pub use register::{BytecodeBank, BytecodeRegister, BytecodeRegisters, BytecodeShape};

pub mod procedure;
