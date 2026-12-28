//! Compile every entry reachable from the selected public roots.
pub use millrace_execution_ir::procedure::ProcedurePlan;
use millrace_expression_ir::routine::Routines;
pub use millrace_type_checker::routine::RoutineError;

pub fn compile_routines(ir: &Routines) -> Result<ProcedurePlan, RoutineError> {
    compile_with_order(ir, |_| {})
}

/// Capture a dependency order for batch checks without storing it in runtime plans.
pub fn compile_with_order(ir: &Routines, visit: impl FnMut(usize)) -> Result<ProcedurePlan, RoutineError> {
    let checked = millrace_type_checker::routine::check(ir, visit)?;

    Ok(millrace_lowering::procedure::lower_procedures(checked))
}

pub use millrace_lowering::procedure::{draw_port, model_draws};
