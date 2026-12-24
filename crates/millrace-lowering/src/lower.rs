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
    let plan = ExecutionPlan::from_parts(inputs, steps, outputs)
        .expect("validated dependencies are topological");
    let plan = if selection.requirements().is_empty() {
        plan
    } else {
        use millrace_assumption_ir::{Comparison, ConstraintRole, PredicateIr};
        use millrace_execution_ir::{RequirementCondition, RequirementPlan};
        use millrace_type_checker::RequirementResolution;
        let mut first = millrace_core::InlineIndex::default();
        let requirements = selection
            .requirements()
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let declaration = item.constraint.declaration;
                let condition = match item.resolution {
                    RequirementResolution::Inactive => RequirementCondition::Inactive,
                    RequirementResolution::Proven => RequirementCondition::Proven,
                    RequirementResolution::Deferred => {
                        let (left, op, right) = match declaration.predicate {
                            PredicateIr::Holds(value) => (value, Comparison::Equal, None),
                            PredicateIr::Compare { left, op, right } => (left, op, Some(right)),
                        };
                        let id = item.constraint.usage.reference.id;
                        if let Some(prior) = first.get(id) {
                            RequirementCondition::Shared(prior)
                        } else {
                            first.insert(id, index);
                            RequirementCondition::Check {
                                guard: declaration.guard.map(plan_operand),
                                left: plan_operand(left),
                                op,
                                right: right.map(plan_operand),
                            }
                        }
                    }
                };
                RequirementPlan {
                    output: item.output,
                    reference: item.constraint.usage.reference,
                    static_only: item.constraint.usage.role == ConstraintRole::RequiredStatic,
                    condition,
                }
            })
            .collect();
        plan.with_requirements(requirements)
            .expect("checked predicate operands")
    };
    let Some(check) = selection.check() else {
        return plan;
    };
    plan.with_check(lower_to_check_plan(selection, check))
        .expect("validated destinations")
}

fn lower_to_check_plan(
    selection: &ValidatedModelSelection<'_>,
    check: &millrace_type_checker::ResolvedCheck,
) -> millrace_execution_ir::CheckPlan {
    use millrace_execution_ir::{AccountSlot, CheckPlan, ReadPlan};
    use millrace_symbols::ObservationSource;

    let mut reads: Box<[_]> = check
        .reads
        .iter()
        .map(|r| ReadPlan {
            input: PlanInputSlot(r.input_index),
            column: r.column,
            source: r.source,
            account: None,
        })
        .collect();
    // Merge in stable account order. Never build an account-sized reverse
    // index or restart the ledger scan for each observation.
    let mut balances: Vec<_> = reads
        .iter_mut()
        .filter_map(|r| match r.source {
            ObservationSource::PreBalance(id) => Some((id, r)),
            _ => None,
        })
        .collect();
    if !balances.is_empty() {
        balances.sort_unstable_by_key(|r| r.0);
        let ledger = selection
            .dependencies()
            .model_ir()
            .ledger
            .as_ref()
            .expect("checked balance");
        let mut accounts = ledger.accounts.keys().enumerate().peekable();
        for (id, read) in balances {
            while accounts.next_if(|(_, key)| **key < id).is_some() {}
            let &(index, key) = accounts.peek().expect("checked account");
            debug_assert_eq!(*key, id);
            read.account = AccountSlot::new(index);
        }
    }
    CheckPlan {
        reader: check.reader,
        inbox: check.inbox,
        sender: check.sender,
        currency: check.currency,
        reads,
    }
}
