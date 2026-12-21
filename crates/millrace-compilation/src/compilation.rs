use millrace_core::RootId;
use millrace_dependency_analysis::dependencies;
use millrace_diagnostics::CompileError;
use millrace_execution_ir::ExecutionPlan;
use millrace_lowering::lower;
use millrace_model_ir::ModelIr;
use millrace_type_checker::{Validated, check};

/// Validate only reachable semantic IR. No execution plan is built here.
pub fn analyze<'a>(model: &'a ModelIr, roots: &[RootId]) -> Result<Validated<'a>, CompileError> {
    check(dependencies(model, roots)?)
}

pub fn compile(model: &ModelIr, root: RootId) -> Result<ExecutionPlan, CompileError> {
    compile_outputs(model, &[root])
}

pub fn compile_outputs(model: &ModelIr, roots: &[RootId]) -> Result<ExecutionPlan, CompileError> {
    Ok(lower(&analyze(model, roots)?))
}
