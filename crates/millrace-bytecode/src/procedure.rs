//! Register bytecode. Large operands and source sites stay in the shared plan.
use millrace_execution_ir::procedure::ProcedurePlan;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Instruction {
    Eval(u32),
    Invariant(u32),
    Assert(u32),
    Return(u32),
    Unless(u32, u32),
    While(u32, u32),
    Jump(u32),
    Leave(u32, u32),
    Iterate(u32, u32),
    Advance(u32),
}

pub struct Code<'a> {
    pub plan: &'a ProcedurePlan,
    pub routines: Vec<Box<[Instruction]>>,
}
