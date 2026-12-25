use millrace::{
    BinaryOperator as B, BindingSource, BytecodeBackend, EvalError, ExecutionPlan, ExpressionId, InputAccess,
    InputBinding, InputId, PlanInput, PlanInputSlot as Slot, PlanOperand as Arg, PlanOperation as Op, PlanOutput,
    PlanStep, PlanStepId as Id, QuantityType, RootId, ScalarValue, Unit,
    optimization::{fuse_repeated_steps, verify_rewrite},
};
use millrace_runtime::{Activation, SingleError};

fn plan(split: bool, reverse: bool) -> ExecutionPlan {
    let ty = QuantityType::rational(Unit::Scalar).into();

    let inputs = [1, 0]
        .into_iter()
        .enumerate()
        .map(|(i, v)| PlanInput {
            id: InputId(i as u64),
            assumption: None,
            binding: InputBinding {
                access: InputAccess::Readable,
                ty,
                source: BindingSource::Fixed(ScalarValue::Integer(v)),
            },
        })
        .collect();

    let divide = |i| PlanStep {
        source: ExpressionId(i),
        operation: Op::Binary {
            op: B::Divide,
            left: Arg::Input(Slot(0)),
            right: Arg::Input(Slot(1)),
        },
        ty,
    };

    let mut steps = vec![divide(4), divide(8)];

    if split {
        steps.push(divide(4))
    }

    let (a, b) = if reverse {
        (1, 0)
    } else {
        (0, 1)
    };

    steps.push(PlanStep {
        source: ExpressionId(10),
        ty,
        operation: Op::Binary {
            op: B::Add,
            left: Arg::Result(Id(a)),
            right: Arg::Result(Id(b)),
        },
    });

    let outputs = vec![
        PlanOutput { root: RootId(0), step: Id(steps.len() - 1) },
        PlanOutput {
            root: RootId(1),
            step: Id(if split {
                2
            } else {
                0
            }),
        },
    ];

    ExecutionPlan::from_parts(inputs, steps.into(), outputs.into()).unwrap()
}

fn fault(plan: &ExecutionPlan) -> (RootId, ExpressionId) {
    let vm = BytecodeBackend { instruction_limit: 100 };
    let program = Activation::prepare(plan, &vm).unwrap();

    let Err(SingleError::Execute(EvalError::Arithmetic { root, expression, .. })) =
        program.evaluate(&Default::default())
    else {
        panic!("expected a fault")
    };

    (root, expression)
}

#[test]
fn sharing_preserves_demand_order_and_failure_identity() {
    let split = plan(true, false);

    assert!(fuse_repeated_steps(&split, 2).is_none());

    let verified = fuse_repeated_steps(&split, 100).unwrap();

    assert_eq!(verified.plan(), &plan(false, false));
    assert_eq!(fault(&split), (RootId(0), ExpressionId(4)));
    assert_eq!(fault(&split), fault(verified.plan()));

    let wrong = plan(false, true);

    assert_eq!(fault(&wrong), (RootId(0), ExpressionId(8)));

    assert!(verify_rewrite(&split, wrong, verified.mapping().into(), 100).is_none())
}
