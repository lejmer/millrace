//! Contracts for one immutable plan, its prepared kernel and independent workers.
mod batch;
mod kernel;

pub use batch::{BatchInputs, BatchOutputs, Column, Destination, InputColumn, OutputColumn, Selection};
pub use kernel::{Backend, EvalError, KernelWorker, PrepareError, PreparedProgram, ScratchLayout, Target};

pub mod dynamics;
