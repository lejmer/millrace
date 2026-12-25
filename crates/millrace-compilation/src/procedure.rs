//! Compile every entry reachable from the selected public roots.
pub use millrace_execution_ir::procedure::ProcedurePlan;
use millrace_expression_ir::routine::Routines;
use millrace_source::SourceSpan;
pub fn compile_routines(ir: &Routines) -> Result<ProcedurePlan, Option<SourceSpan>> {
    let checked = millrace_type_checker::routine::check(ir)?;
    Ok(millrace_lowering::procedure::lower_procedures(checked))
}
