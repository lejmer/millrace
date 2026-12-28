//! Safe Rust AOT backend. Compile the generated module in the consumer,
//! then pass its BACKEND to the same runtime as the portable VM.
mod emit;
pub mod kernel_math;
mod prepare;
mod worker;

pub use emit::generate;
use millrace_backend::{EvalError, ScratchLayout};
use millrace_core::ColumnId;
use millrace_execution_ir::ExecutionPlan;
pub use millrace_numerics::{ArithmeticError, Rational};
use millrace_symbols::ValueType;
pub use worker::{Cell, Frame};

type Kernel = fn(&mut Frame<'_>) -> Result<(), EvalError>;

/// Linked code is trusted like any other statically linked implementation.
/// The fingerprint prevents pairing it with incompatible operations.
#[derive(Clone, Copy)]
pub struct Linked {
    fingerprint: [u8; 32],
    kernel: Kernel,
}

impl Linked {
    #[doc(hidden)]
    pub const fn new(fingerprint: [u8; 32], kernel: Kernel) -> Self {
        Self { fingerprint, kernel }
    }
}

enum Source {
    Column(usize),
    Fixed(Cell),
}

struct Program<'p> {
    plan: &'p ExecutionPlan,
    columns: Vec<(ColumnId, ValueType)>,
    sources: Vec<Source>,
    layout: ScratchLayout,
    kernel: Kernel,
}
