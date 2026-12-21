use millrace_execution_ir::{
    ExecutionPlan, InputSlot, Operation, Output, PlanInput, Step, StepId, Value,
};
use millrace_expression_ir::{Expression, Operand};
use millrace_type_checker::Validated;

/// Preserve the validated dependency order, branch edges and every output use.
///
/// ```compile_fail
/// use millrace_lowering::lower;
/// use millrace_expression_ir::Expression;
/// let unchecked = Expression::One;
/// let _ = lower(&unchecked);
/// ```
pub fn lower(checked: &Validated<'_>) -> ExecutionPlan {
    let graph = checked.graph();
    let inputs = checked
        .bindings()
        .iter()
        .map(|input| PlanInput {
            id: input.id,
            binding: input.binding,
            assumption: input.assumption,
        })
        .collect();
    let step = |id| StepId(graph.position(id).expect("validated expression"));
    let value = |operand| match operand {
        Operand::Input(id) => {
            Value::Input(InputSlot(graph.input_index(id).expect("validated input")))
        }
        Operand::Expression(id) => Value::Result(step(id)),
    };
    let steps = graph
        .definitions()
        .iter()
        .zip(checked.types())
        .map(|(node, &ty)| {
            let operation = match *node.expression {
                Expression::Zero(quantity) => Operation::Zero(quantity),
                Expression::One => Operation::One,
                Expression::Floor(input) => Operation::Floor(value(input)),
                Expression::Binary { op, left, right } => Operation::Binary {
                    op,
                    left: value(left),
                    right: value(right),
                },
                Expression::If {
                    guard,
                    when_true,
                    when_false,
                } => Operation::Branch {
                    guard: value(guard),
                    when_true: value(when_true),
                    when_false: value(when_false),
                },
                Expression::Custom { .. } => unreachable!("unsupported in validated models"),
            };
            Step {
                source: node.id,
                operation,
                ty,
            }
        })
        .collect();
    let outputs = graph
        .roots()
        .iter()
        .map(|&(root, id)| Output {
            root,
            value: step(id),
        })
        .collect();
    ExecutionPlan::from_parts(inputs, steps, outputs)
        .expect("validated dependencies are topological")
}
