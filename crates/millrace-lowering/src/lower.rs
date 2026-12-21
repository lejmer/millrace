use millrace_execution_ir::{
    ExecutionPlan, PlanInput, PlanInputSlot, PlanOperand, PlanOperation, PlanOutput, PlanStep,
    PlanStepId,
};
use millrace_expression_ir::{ExpressionIr, OperandIr};
use millrace_type_checker::ValidatedModelSelection;

/// Preserve the validated dependency order, branch edges and every output use.
///
/// ```compile_fail,E0308
/// use millrace_lowering::lower_to_execution_plan;
/// use millrace_expression_ir::ExpressionIr;
/// let unchecked = ExpressionIr::One;
/// let _ = lower_to_execution_plan(&unchecked);
/// ```
pub fn lower_to_execution_plan(selection: &ValidatedModelSelection<'_>) -> ExecutionPlan {
    let graph = selection.dependencies();
    let inputs = selection
        .resolved_inputs()
        .iter()
        .map(|input| PlanInput {
            id: input.id,
            binding: input.binding,
            assumption: input.assumption,
        })
        .collect();
    let plan_step_id = |id| PlanStepId(graph.expression_index(id).expect("validated expression"));
    let plan_operand = |operand| match operand {
        OperandIr::Input(id) => PlanOperand::Input(PlanInputSlot(
            graph.input_index(id).expect("validated input"),
        )),
        OperandIr::Expression(id) => PlanOperand::Result(plan_step_id(id)),
    };
    let steps = graph
        .definitions()
        .iter()
        .zip(selection.expression_types())
        .map(|(node, &ty)| {
            let operation = match *node.expression {
                ExpressionIr::Zero(quantity) => PlanOperation::Zero(quantity),
                ExpressionIr::One => PlanOperation::One,
                ExpressionIr::Floor(input) => PlanOperation::Floor(plan_operand(input)),
                ExpressionIr::Binary { op, left, right } => PlanOperation::Binary {
                    op,
                    left: plan_operand(left),
                    right: plan_operand(right),
                },
                ExpressionIr::If {
                    guard,
                    when_true,
                    when_false,
                } => PlanOperation::Branch {
                    guard: plan_operand(guard),
                    when_true: plan_operand(when_true),
                    when_false: plan_operand(when_false),
                },
                ExpressionIr::Custom { .. } => unreachable!("unsupported in validated models"),
            };
            PlanStep {
                source: node.id,
                operation,
                ty,
            }
        })
        .collect();
    let outputs = graph
        .roots()
        .iter()
        .map(|&(root, id)| PlanOutput {
            root,
            step: plan_step_id(id),
        })
        .collect();
    ExecutionPlan::from_parts(inputs, steps, outputs)
        .expect("validated dependencies are topological")
}
