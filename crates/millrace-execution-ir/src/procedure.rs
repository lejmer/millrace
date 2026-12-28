use millrace_expression_ir::routine::{Operation, Slot};
use millrace_source::SourceSpan;
use millrace_symbols::Type;
use std::sync::Arc;

#[derive(Debug)]
pub struct ProcedurePlan {
    pub ports: Vec<Type>,
    pub routines: Vec<Procedure>,
    pub roots: Vec<(String, usize)>,
}

#[derive(Debug)]
pub struct Procedure {
    /// A source procedure consumes call depth and work. A shared definition does not.
    pub callable: bool,
    pub name: Arc<str>,
    pub parameters: millrace_symbols::Inputs,
    pub slots: Vec<Type>,
    pub result: Type,
    pub steps: Vec<(SourceSpan, Step)>,
}

#[derive(Debug)]
pub enum Step {
    Set(Slot, Operation),
    Assert(Slot, bool),
    Return(Slot),
    Unless(Slot, usize),
    Jump(usize),
    /// Target PC and number of enclosing loop counters to drop.
    Leave(usize, usize),
    Iterate {
        item: Slot,
        source: Slot,
        end: Option<Slot>,
        inclusive: bool,
        exit: usize,
    },
    Advance(usize),
    /// A counter-free loop. The head computes the condition from local state.
    While {
        head: usize,
        test: Slot,
        exit: usize,
    },
    Resume(usize),
}
