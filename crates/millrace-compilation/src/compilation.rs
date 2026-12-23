use millrace_core::RootId;
use millrace_dependency_analysis::collect_expression_dependencies;
use millrace_diagnostics::{CompileError, LedgerError, ScheduleError};
use millrace_execution_ir::{ExecutionPlan, SchedulePlan, SettlementPlan};
use millrace_lowering::lower_to_execution_plan;
use millrace_model_ir::ModelIr;
use millrace_type_checker::{ValidatedModelSelection, type_check_selection};

/// Validate the requested outputs and their transitive dependencies.
/// Unreachable definitions can remain incomplete. Both arms of a reachable
/// branch must type-check even when only one arm will run.
pub fn validate_outputs<'a>(
    model: &'a ModelIr,
    roots: &[RootId],
) -> Result<ValidatedModelSelection<'a>, CompileError> {
    type_check_selection(collect_expression_dependencies(model, roots)?)
}

/// Validate and lower a single output with its dependencies.
pub fn compile_output(model: &ModelIr, root: RootId) -> Result<ExecutionPlan, CompileError> {
    compile_outputs(model, &[root])
}

/// Validate and lower several outputs together, sharing common definitions.
pub fn compile_outputs(model: &ModelIr, roots: &[RootId]) -> Result<ExecutionPlan, CompileError> {
    Ok(lower_to_execution_plan(&validate_outputs(model, roots)?))
}

/// Compile the model's fixed event calendar independently of numerical outputs.
pub fn compile_schedule(model: &ModelIr) -> Result<SchedulePlan, ScheduleError> {
    Ok(crate::lower_to_schedule_plan(&crate::validate_schedule(
        model,
    )?))
}

/// Compile a closed ledger and the calendar that requests its payments.
pub fn compile_settlement(model: &ModelIr) -> Result<SettlementPlan, LedgerError> {
    Ok(crate::lower_to_settlement_plan(
        &crate::validate_settlement(model)?,
    ))
}
