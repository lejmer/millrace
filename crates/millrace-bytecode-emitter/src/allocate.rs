use millrace_bytecode::{BytecodeBank, BytecodeProgram, BytecodeRegisters, BytecodeShape};
use millrace_execution_ir::ExecutionPlan;

use crate::BytecodeEmissionError;
use crate::schedule::{Domain, Location, Schedule, ScheduledValue};
use crate::select::select_instruction;

#[derive(Default)]
struct Slots {
    count: u32,
    free: Vec<u32>,
}

impl Slots {
    fn acquire(&mut self) -> Result<u32, BytecodeEmissionError> {
        if let Some(slot) = self.free.pop() {
            return Ok(slot);
        }
        let slot = self.count;
        self.count = slot
            .checked_add(1)
            .ok_or(BytecodeEmissionError::SlotOverflow)?;
        Ok(slot)
    }
}

#[derive(Default)]
struct Bank {
    scalar: Slots,
    vector: Slots,
}

impl Bank {
    fn counts(&self) -> BytecodeBank {
        BytecodeBank {
            scalars: self.scalar.count,
            vectors: self.vector.count,
        }
    }
}

#[derive(Default)]
struct Allocator {
    integers: Bank,
    rationals: Bank,
    booleans: Bank,
}

impl Allocator {
    fn slots(&mut self, value: ScheduledValue) -> &mut Slots {
        let bank = match value.domain {
            Domain::Integer => &mut self.integers,
            Domain::Rational => &mut self.rationals,
            Domain::Boolean => &mut self.booleans,
        };
        match value.shape {
            BytecodeShape::Scalar => &mut bank.scalar,
            BytecodeShape::Vector => &mut bank.vector,
        }
    }

    fn counts(&self) -> BytecodeRegisters {
        BytecodeRegisters {
            integers: self.integers.counts(),
            rationals: self.rationals.counts(),
            booleans: self.booleans.counts(),
        }
    }
}

/// Linear scan in instruction order. Allocate before releasing reads:
/// no instruction needs to support in-place aliasing. A branch destination
/// remains live from its first write across Else until its final use.
pub(super) fn allocate_registers(
    plan: &ExecutionPlan,
    schedule: Schedule,
) -> Result<BytecodeProgram<'_>, BytecodeEmissionError> {
    let Schedule {
        actions,
        sources,
        mut values,
        constants,
    } = schedule;
    let mut allocator = Allocator::default();
    let mut code = Vec::with_capacity(actions.len());
    for (pc, action) in actions.into_iter().enumerate() {
        if let Some(dst) = action.destination() {
            let value = &mut values[dst.0];
            if matches!(value.location, Location::Temporary) {
                value.location = Location::Register(allocator.slots(*value).acquire()?);
            }
        }
        code.push(select_instruction(action, &values, sources[pc])?);
        for id in action.reads().into_iter().flatten() {
            let value = values[id.0];
            if value.last_read == pc
                && let Location::Register(index) = value.location
            {
                allocator.slots(value).free.push(index);
            }
        }
    }
    BytecodeProgram::from_parts(
        plan,
        allocator.counts(),
        constants,
        code.into_boxed_slice(),
        sources.into_boxed_slice(),
    )
    .map_err(BytecodeEmissionError::SourceMap)
}
