//! Register bytecode. Operands and source sites stay in the shared plan.
use millrace_execution_ir::procedure::ProcedurePlan;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Instruction {
    Eval,
    Invariant,
    Assert,
    Return,
    Unless,
    While,
    Jump,
    Leave,
    Iterate,
    Advance,
}

pub struct Code<'a> {
    pub plan: &'a ProcedurePlan,
    pub routines: Vec<Box<[Instruction]>>,
}
