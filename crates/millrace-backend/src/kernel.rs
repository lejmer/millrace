use std::num::NonZeroUsize;

use millrace_core::{ColumnId, ExpressionId, InputId, InstanceId, RootId};
use millrace_execution_ir::ExecutionPlan;
use millrace_numerics::ArithmeticError;
use millrace_symbols::InputDomainError;

use crate::{BatchInputs, BatchOutputs};

/// M1 has one exact replay contract and one kernel per plan. A backend
/// must reject any layout or operation it cannot execute exactly.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Target {
    pub max_lanes: NonZeroUsize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScratchLayout {
    pub max_lanes: NonZeroUsize,
    /// Worker buffer payload, excluding the handle and allocator overhead.
    pub bytes: usize,
}

pub trait Backend {
    fn prepare<'p>(
        &self,
        plan: &'p ExecutionPlan,
        target: Target,
    ) -> Result<Box<dyn PreparedProgram + 'p>, PrepareError>;
}

pub trait PreparedProgram: Send + Sync {
    fn scratch_layout(&self) -> ScratchLayout;
    /// Each worker owns its scratch. It cannot outlive this program or
    /// accidentally use scratch prepared for another revision.
    fn create_worker(&self) -> Box<dyn KernelWorker + '_>;
}

pub trait KernelWorker: Send {
    /// Evaluate only selected rows. Write provisional values in selection
    /// order. On error the caller must discard the entire logical attempt.
    fn evaluate(
        &mut self,
        inputs: BatchInputs<'_>,
        outputs: BatchOutputs<'_, '_>,
    ) -> Result<(), EvalError>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrepareError {
    InvalidInput(InputId),
    UnsupportedStep(ExpressionId),
    DuplicateRoot(RootId),
    ScratchTooLarge,
    InstructionLimit {
        limit: usize,
        root: RootId,
        expression: ExpressionId,
    },
    ProgramTooLarge,
    InvalidProgram,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvalError {
    Requirement {
        row: usize,
        instance: InstanceId,
        root: RootId,
        reference: millrace_symbols::AssumptionRef,
        left: millrace_symbols::ScalarValue,
        op: millrace_expression_ir::Comparison,
        right: millrace_symbols::ScalarValue,
    },
    TooManyLanes {
        requested: usize,
        capacity: usize,
    },
    InvalidRow {
        lane: usize,
    },
    InputLayout {
        column: ColumnId,
    },
    OutputLayout {
        root: RootId,
    },
    ColumnCount {
        expected: usize,
        actual: usize,
    },
    OutputCount {
        expected: usize,
        actual: usize,
    },
    InvalidInput {
        instance: InstanceId,
        input: InputId,
        reason: InputDomainError,
    },
    Arithmetic {
        instance: InstanceId,
        root: RootId,
        expression: ExpressionId,
        reason: ArithmeticError,
    },
}

impl millrace_diagnostics::Diagnostic for EvalError {
    fn sites(&self) -> [Option<millrace_diagnostics::DiagnosticSite>; 2] {
        use millrace_diagnostics::DiagnosticSite::{
            Constraint, Expression, Input, Output, Premise,
        };
        match *self {
            Self::Requirement {
                root, reference, ..
            } => [Some(Constraint(root, reference)), Some(Premise(reference))],
            Self::Arithmetic {
                root, expression, ..
            } => [Some(Expression(expression)), Some(Output(root))],
            Self::InvalidInput { input, .. } => [Some(Input(input)), None],
            _ => [None, None],
        }
    }
    fn code(&self) -> millrace_diagnostics::DiagnosticCode {
        use millrace_diagnostics::DiagnosticCode;
        match self {
            Self::Requirement { .. } => DiagnosticCode::RuntimeRequirementViolated,
            Self::InvalidInput { .. } => DiagnosticCode::InvalidInput,
            Self::Arithmetic { .. } => DiagnosticCode::ArithmeticFailure,
            _ => DiagnosticCode::InvalidBatch,
        }
    }
}
