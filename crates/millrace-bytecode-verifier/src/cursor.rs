use std::collections::BTreeMap;

use millrace_bytecode::{
    BytecodeBinary, BytecodeInstruction as Op, BytecodeOperand, BytecodeProgram, BytecodeRegister,
};
use millrace_execution_ir::PlanStepId;
use millrace_expression_ir::BinaryOperator;

use crate::BytecodeViolation as Violation;
use crate::value::{Domain, Physical, Slot, Value};

/// A write replaces all evidence for the previous occupant, including on
/// inactive lanes. Only the structured join can extend an arm's coverage.
pub(super) struct Cursor<'a> {
    pub program: &'a BytecodeProgram<'a>,
    pub pc: usize,
    pub output: usize,
    // Sparse even when a malformed table declares billions of slots.
    writers: BTreeMap<Slot, usize>,
}

impl<'a> Cursor<'a> {
    pub fn new(program: &'a BytecodeProgram<'a>) -> Self {
        Self {
            program,
            pc: 0,
            output: 0,
            writers: BTreeMap::new(),
        }
    }

    fn at(&self, id: PlanStepId) -> Result<Op, Violation> {
        let source = self
            .program
            .sources()
            .get(self.pc)
            .ok_or(Violation::UnexpectedEnd)?;
        if source.step != id || source.demand.0 as usize != self.output {
            return Err(Violation::WrongSource);
        }
        Ok(self.program.instructions()[self.pc])
    }

    fn read<T: Physical>(
        &self,
        expected: Value,
        actual: BytecodeOperand<T>,
    ) -> Result<(), Violation> {
        expected.check(self.program, &self.writers, actual)
    }

    fn destination<T: Physical>(
        &self,
        id: PlanStepId,
        register: BytecodeRegister<T>,
        vector: bool,
    ) -> Result<Slot, Violation> {
        let slot = Slot::checked(self.program, register)?;
        if slot.domain != Domain::of(self.program.plan().steps()[id.index()].ty) {
            return Err(Violation::WrongDomain);
        }
        if slot.vector != vector {
            return Err(Violation::WrongShape);
        }
        Ok(slot)
    }

    fn write(&mut self, slot: Slot) -> Value {
        let pc = self.pc;
        self.writers.insert(slot, pc);
        self.pc += 1;
        Value::Definition(slot, pc)
    }

    fn operands<T: Physical, U: Physical>(
        &self,
        id: PlanStepId,
        binary: BytecodeBinary<T, U>,
        a: Value,
        b: Value,
    ) -> Result<Slot, Violation> {
        self.read(a, binary.left)?;
        self.read(b, binary.right)?;
        let slot = self.destination(id, binary.destination, a.vector() || b.vector())?;
        if a.occupies(slot) || b.occupies(slot) {
            return Err(Violation::AliasedDestination);
        }
        Ok(slot)
    }

    fn promote(&mut self, id: PlanStepId, input: Value) -> Result<Value, Violation> {
        if input.domain() != Domain::Integer {
            return Ok(input);
        }
        let Op::IntegerToRational { destination, value } = self.at(id)? else {
            return Err(Violation::WrongOperation);
        };
        self.read(input, value)?;
        let slot = self.destination(id, destination, input.vector())?;
        Ok(self.write(slot))
    }

    pub fn binary(
        &mut self,
        id: PlanStepId,
        op: BinaryOperator,
        mut a: Value,
        mut b: Value,
    ) -> Result<Value, Violation> {
        use BinaryOperator::{Add, Divide, Greater, Max, Multiply, Subtract};
        if op == Divide || (op == Multiply && [a.domain(), b.domain()].contains(&Domain::Rational))
        {
            a = self.promote(id, a)?;
            b = self.promote(id, b)?;
        }
        let slot = match (op, self.at(id)?) {
            (Add, Op::AddInteger(x))
            | (Subtract, Op::SubtractInteger(x))
            | (Multiply, Op::MultiplyInteger(x))
            | (Max, Op::MaxInteger(x)) => self.operands(id, x, a, b)?,
            (Add, Op::AddRational(x))
            | (Subtract, Op::SubtractRational(x))
            | (Multiply, Op::MultiplyRational(x))
            | (Divide, Op::DivideRational(x))
            | (Max, Op::MaxRational(x)) => self.operands(id, x, a, b)?,
            (Greater, Op::GreaterInteger(x)) => self.operands(id, x, a, b)?,
            (Greater, Op::GreaterRational(x)) => self.operands(id, x, a, b)?,
            _ => return Err(Violation::WrongOperation),
        };
        Ok(self.write(slot))
    }

    fn copy_slot(&self, id: PlanStepId, input: Value) -> Result<Slot, Violation> {
        let slot = match self.at(id)? {
            Op::CopyInteger { destination, value } => {
                self.read(input, value)?;
                Slot::checked(self.program, destination)?
            }
            Op::CopyRational { destination, value } => {
                self.read(input, value)?;
                Slot::checked(self.program, destination)?
            }
            Op::CopyBoolean { destination, value } => {
                self.read(input, value)?;
                Slot::checked(self.program, destination)?
            }
            _ => return Err(Violation::WrongOperation),
        };
        if input.occupies(slot) {
            return Err(Violation::AliasedDestination);
        }
        if slot.domain != Domain::of(self.program.plan().steps()[id.index()].ty) {
            return Err(Violation::WrongDomain);
        }
        Ok(slot)
    }

    pub fn copy(&mut self, id: PlanStepId, input: Value) -> Result<Value, Violation> {
        let slot = self.copy_slot(id, input)?;
        if slot.vector != input.vector() {
            return Err(Violation::WrongShape);
        }
        Ok(self.write(slot))
    }

    pub fn floor(&mut self, id: PlanStepId, input: Value) -> Result<Value, Violation> {
        if input.domain() == Domain::Integer {
            return self.copy(id, input);
        }
        let Op::FloorRational { destination, value } = self.at(id)? else {
            return Err(Violation::WrongOperation);
        };
        self.read(input, value)?;
        let slot = self.destination(id, destination, input.vector())?;
        Ok(self.write(slot))
    }

    pub fn begin(&mut self, id: PlanStepId, guard: Value) -> Result<(), Violation> {
        let Op::BeginIf(actual) = self.at(id)? else {
            return Err(Violation::InvalidScope);
        };
        self.read(guard, actual)?;
        self.pc += 1;
        Ok(())
    }

    pub fn arm(&mut self, id: PlanStepId, start: usize, input: Value) -> Result<Slot, Violation> {
        // A final local computation can target the merge slot directly.
        // An inherited value cannot stand in for a missing arm write.
        if matches!(self.at(id)?, Op::Else | Op::EndIf) {
            if let Value::Definition(slot, writer) = input
                && writer >= start
                && writer + 1 == self.pc
                && slot.domain == Domain::of(self.program.plan().steps()[id.index()].ty)
            {
                return Ok(slot);
            }
            return Err(Violation::IncompleteMerge);
        }
        let slot = self.copy_slot(id, input)?;
        self.write(slot);
        Ok(slot)
    }

    pub fn otherwise(&mut self, id: PlanStepId) -> Result<(), Violation> {
        if self.at(id)? != Op::Else {
            return Err(Violation::InvalidScope);
        }
        self.pc += 1;
        Ok(())
    }

    pub fn join(&mut self, id: PlanStepId, slot: Slot) -> Result<Value, Violation> {
        if self.at(id)? != Op::EndIf {
            return Err(Violation::InvalidScope);
        }
        // Both children wrote this slot on complementary masks. The join
        // defines the only new value available under the restored mask.
        Ok(self.write(slot))
    }

    pub fn require(
        &mut self,
        id: PlanStepId,
        index: usize,
        a: Value,
        b: Option<Value>,
    ) -> Result<(), Violation> {
        let invalid = Violation::WrongOperation;
        let actual = match self.at(id)? {
            Op::RequireInteger(i, left, right) => {
                self.read(a, left)?;
                self.read(b.ok_or(invalid)?, right)?;
                i
            }
            Op::RequireRational(i, left, right) => {
                self.read(a, left)?;
                self.read(b.ok_or(invalid)?, right)?;
                i
            }
            Op::RequireBoolean(i, left, right) => {
                self.read(a, left)?;
                match (b, right) {
                    (Some(expected), Some(value)) => self.read(expected, value)?,
                    (None, None) => {}
                    _ => return Err(invalid),
                }
                i
            }
            _ => return Err(invalid),
        };
        if actual as usize != index {
            return Err(invalid);
        }
        self.pc += 1;
        Ok(())
    }

    pub fn end_requirement(&mut self, id: PlanStepId) -> Result<(), Violation> {
        self.otherwise(id)?;
        if self.at(id)? != Op::EndIf {
            return Err(Violation::InvalidScope);
        }
        self.pc += 1;
        Ok(())
    }

    pub fn store(&mut self, id: PlanStepId, expected: Value) -> Result<(), Violation> {
        let output = match self.at(id)? {
            Op::StoreInteger { output, value } => {
                self.read(expected, value)?;
                output
            }
            Op::StoreRational { output, value } => {
                self.read(expected, value)?;
                output
            }
            Op::StoreBoolean { output, value } => {
                self.read(expected, value)?;
                output
            }
            _ => return Err(Violation::WrongOutput),
        };
        if output.0 as usize != self.output {
            return Err(Violation::WrongOutput);
        }
        self.pc += 1;
        Ok(())
    }
}
