use std::hint::black_box;
use std::time::Instant;

use millrace::{
    BinaryOperator, BindingSource, ColumnId, ExecutionPlan, ExpressionId, ExpressionIr, InputAccess, InputBinding,
    InputId, InputIr, ModelBuilder, OperandIr, PlanOperand, PlanOperation, PlanOutput, PlanStep, PlanStepId,
    QuantityType, RootId, ScalarValue, Unit, ValueType, compile_outputs,
};
use millrace_bytecode::BytecodeInstruction::{
    AddInteger, BeginIf, CopyInteger, DivideRational, Else, EndIf, IntegerToRational, MultiplyInteger, StoreInteger,
    StoreRational, SubtractInteger,
};
use millrace_bytecode::{BytecodeOperand, BytecodeOutputSlot, BytecodeShape};
use millrace_bytecode_emitter::{BytecodeEmissionError, emit_bytecode};
use millrace_bytecode_verifier::verify_bytecode;
use millrace_numerics::Rational;

use super::{column, fund_plan};

fn result(id: u64) -> OperandIr {
    OperandIr::Expression(ExpressionId(id))
}

fn input(id: u64) -> OperandIr {
    OperandIr::Input(InputId(id))
}

fn fixed(ty: ValueType, value: ScalarValue) -> InputIr {
    InputIr::Direct(InputBinding {
        ty,
        source: BindingSource::Fixed(value),
        access: InputAccess::Readable,
    })
}

fn compile(mut model: ModelBuilder, expressions: &[ExpressionIr], ids: &[u64]) -> ExecutionPlan {
    for (index, &expr) in expressions.iter().enumerate() {
        model.define_expression(ExpressionId(index as u64 + 1), expr).unwrap();
    }

    let mut roots = Vec::new();

    for (i, &id) in ids.iter().enumerate() {
        let root = RootId(100 + i as u64);

        model.declare_output(root, ExpressionId(id)).unwrap();
        roots.push(root);
    }

    compile_outputs(model.as_ir(), &roots).unwrap()
}

fn integer_columns(count: u64) -> ModelBuilder {
    let mut model = ModelBuilder::new();

    for i in 1..=count {
        model
            .bind_quantity_column(InputId(i), QuantityType::integer(Unit::Scalar))
            .unwrap();
    }

    model
}

#[test]
fn guarded_quotient_is_never_hoisted_or_read_from_an_unrelated_arm() {
    // q = x/y. First root uses q on A, second uses q on !B.
    // The third root finally demands q unconditionally.
    let mut model = integer_columns(2);

    for id in [3, 4] {
        model
            .declare_input(
                InputId(id),
                InputIr::Direct(InputBinding::column(ColumnId(id), ValueType::Boolean)),
            )
            .unwrap();
    }

    let plan = compile(
        model,
        &[
            ExpressionIr::binary(BinaryOperator::Divide, input(1), input(2)),
            ExpressionIr::One,
            ExpressionIr::If {
                guard: input(3),
                when_true: result(1),
                when_false: result(2),
            },
            ExpressionIr::If {
                guard: input(4),
                when_true: result(2),
                when_false: result(1),
            },
        ],
        &[3, 4, 1, 1],
    );

    let verified = verify_bytecode(emit_bytecode(&plan, 64).unwrap()).unwrap();
    let program = verified.program();
    let mut arm = None;
    let mut divisions = Vec::new();
    let mut promotions = Vec::new();

    for (&op, &source) in program.instructions().iter().zip(program.sources()) {
        match op {
            BeginIf(_) => arm = Some(true),
            Else => arm = Some(false),
            EndIf => arm = None,
            IntegerToRational { destination, .. } => promotions.push(destination),
            DivideRational(args) => {
                assert_eq!(plan.steps()[source.step.index()].source, ExpressionId(1));
                assert_eq!(promotions.len(), 2);
                assert_ne!(promotions[0], promotions[1]);
                assert_eq!(args.left, promotions[0].into());
                assert_eq!(args.right, promotions[1].into());
                assert_ne!(args.destination, promotions[0]);
                assert_ne!(args.destination, promotions[1]);
                divisions.push((source.demand.0, arm));
                promotions.clear();
            }
            _ => {}
        }
    }

    assert_eq!(divisions, [(0, Some(true)), (1, Some(false)), (2, None)]);

    let stores: Vec<_> = program
        .instructions()
        .iter()
        .filter_map(|op| match op {
            StoreRational { output, value } => Some((output.0, *value)),
            _ => None,
        })
        .collect();

    assert_eq!(stores.len(), 4);
    assert_eq!(stores[2].1, stores[3].1);
}

#[test]
fn repeated_operands_do_not_release_a_slot_twice_or_overwrite_a_live_sibling() {
    let plan = compile(
        integer_columns(2),
        &[
            ExpressionIr::binary(BinaryOperator::Add, input(1), input(2)),
            ExpressionIr::binary(BinaryOperator::Multiply, result(1), result(1)),
            ExpressionIr::binary(BinaryOperator::Subtract, input(1), input(2)),
            ExpressionIr::binary(BinaryOperator::Add, input(1), result(3)),
            ExpressionIr::binary(BinaryOperator::Subtract, result(2), result(4)),
        ],
        &[5],
    );

    let verified = verify_bytecode(emit_bytecode(&plan, 6).unwrap()).unwrap();
    let code = verified.program();

    let [
        AddInteger(sum),
        MultiplyInteger(square),
        SubtractInteger(diff),
        AddInteger(next),
        SubtractInteger(last),
        StoreInteger { value, .. },
    ] = code.instructions()
    else {
        panic!("unexpected schedule")
    };

    assert_eq!(square.left, sum.destination.into());
    assert_eq!(square.right, square.left);
    assert_eq!(diff.destination, sum.destination);
    assert_ne!(next.destination, diff.destination);
    assert_ne!(square.destination, next.destination);
    assert_eq!(next.right, diff.destination.into());
    assert_eq!(last.left, square.destination.into());
    assert_eq!(last.right, next.destination.into());
    assert_eq!(*value, last.destination.into());
    assert_eq!(code.registers().integers.vectors, 3);
}

#[test]
fn a_vector_only_in_the_false_arm_widens_both_writes() {
    let mut model = integer_columns(1);

    model
        .declare_input(InputId(2), fixed(ValueType::Boolean, ScalarValue::Boolean(false)))
        .unwrap();

    let plan = compile(
        model,
        &[
            ExpressionIr::Zero(QuantityType::integer(Unit::Scalar)),
            ExpressionIr::If {
                guard: input(2),
                when_true: result(1),
                when_false: input(1),
            },
        ],
        &[2],
    );

    let verified = verify_bytecode(emit_bytecode(&plan, 7).unwrap()).unwrap();
    let code = verified.program();

    let [
        BeginIf(BytecodeOperand::Constant(0)),
        CopyInteger { destination: zero, .. },
        CopyInteger { destination: a, value: x },
        Else,
        CopyInteger { destination: b, value: y },
        EndIf,
        StoreInteger { value, .. },
    ] = code.instructions()
    else {
        panic!("expected structured branch")
    };

    assert_eq!(zero.shape, BytecodeShape::Scalar);
    assert_eq!(*x, (*zero).into());
    assert_eq!(*y, column(0));
    assert_eq!(a, b);
    assert_eq!(a.shape, BytecodeShape::Vector);
    assert_eq!(*value, (*a).into());
    assert_eq!(code.constants().booleans.as_ref(), [false]);
}

#[test]
fn repeated_column_and_reduced_literals_share_storage_but_keep_input_identities() {
    let mut model = ModelBuilder::new();
    let ty = QuantityType::rational(Unit::Scalar);

    for id in [1, 2] {
        model
            .declare_input(InputId(id), InputIr::Direct(InputBinding::column(ColumnId(900), ty)))
            .unwrap();
    }

    for (id, value) in [
        (3, ScalarValue::Ratio { numerator: 6, denominator: 3 }),
        (4, ScalarValue::Integer(2)),
    ] {
        model.declare_input(InputId(id), fixed(ty.into(), value)).unwrap();
    }

    let plan = compile(
        model,
        &[
            ExpressionIr::binary(BinaryOperator::Subtract, input(1), input(2)),
            ExpressionIr::binary(BinaryOperator::Multiply, input(3), input(4)),
        ],
        &[1, 2],
    );

    let verified = verify_bytecode(emit_bytecode(&plan, 4).unwrap()).unwrap();
    let code = verified.program();

    assert_eq!(code.plan().inputs().len(), 4);
    assert_eq!(code.constants().rationals.as_ref(), [Rational::from(2)]);

    let [
        millrace_bytecode::BytecodeInstruction::SubtractRational(first),
        StoreRational { .. },
        millrace_bytecode::BytecodeInstruction::MultiplyRational(second),
        StoreRational { output, value },
    ] = code.instructions()
    else {
        panic!("unexpected binding schedule")
    };

    assert_eq!(first.left, column(0));
    assert_eq!(first.right, first.left);
    assert_eq!(second.left, BytecodeOperand::Constant(0));
    assert_eq!(second.right, second.left);
    assert_eq!(*output, BytecodeOutputSlot(1));
    assert_eq!(value.shape(), BytecodeShape::Scalar);
}

#[test]
fn integer_floor_and_boolean_branch_keep_their_own_banks() {
    use millrace_bytecode::BytecodeInstruction::{CopyBoolean, GreaterInteger, MaxInteger, StoreBoolean};

    let plan = compile(
        integer_columns(2),
        &[
            ExpressionIr::Floor(input(1)),
            ExpressionIr::binary(BinaryOperator::Max, result(1), input(2)),
            ExpressionIr::binary(BinaryOperator::Greater, result(2), input(2)),
            ExpressionIr::binary(BinaryOperator::Greater, input(2), input(1)),
            ExpressionIr::If {
                guard: result(3),
                when_true: result(4),
                when_false: result(3),
            },
        ],
        &[5],
    );

    let verified = verify_bytecode(emit_bytecode(&plan, 10).unwrap()).unwrap();
    let program = verified.program();

    let [
        CopyInteger { destination: rounded, .. },
        MaxInteger(max),
        GreaterInteger(guard),
        BeginIf(condition),
        GreaterInteger(inner),
        CopyBoolean { destination: a, value: x },
        Else,
        CopyBoolean { destination: b, value: y },
        EndIf,
        StoreBoolean { value, .. },
    ] = program.instructions()
    else {
        panic!("expected integer operations followed by a Boolean merge")
    };

    assert_eq!(max.left, (*rounded).into());
    assert_eq!(guard.left, max.destination.into());
    assert_eq!(*condition, guard.destination.into());
    assert_eq!(*x, inner.destination.into());
    assert_eq!(*y, *condition);
    assert_eq!(a, b);
    assert_ne!(*a, guard.destination);
    assert_ne!(inner.destination, guard.destination);
    assert_eq!(*value, (*a).into());
    assert_eq!(program.registers().rationals, Default::default());
}

#[test]
fn incompatible_physical_result_is_an_emission_error() {
    let bad = ExecutionPlan::from_parts(
        Box::new([]),
        Box::new([PlanStep {
            source: ExpressionId(42),
            operation: PlanOperation::Zero(QuantityType::integer(Unit::Scalar)),
            ty: ValueType::Boolean,
        }]),
        Box::new([PlanOutput { root: RootId(99), step: PlanStepId(0) }]),
    )
    .unwrap();

    assert!(matches!(
        emit_bytecode(&bad, 2),
        Err(BytecodeEmissionError::InvalidSignature(_))
    ));
}

// Direct plans isolate the emitter from model construction and semantic analysis.
pub(super) fn chain(depth: usize, branch: bool) -> ExecutionPlan {
    let ty = QuantityType::rational(Unit::Scalar).into();

    let mut steps = vec![PlanStep {
        source: ExpressionId(1),
        operation: PlanOperation::One,
        ty,
    }];

    if branch {
        steps.push(PlanStep {
            source: ExpressionId(2),
            operation: PlanOperation::Binary {
                op: BinaryOperator::Greater,
                left: PlanOperand::Result(PlanStepId(0)),
                right: PlanOperand::Result(PlanStepId(0)),
            },
            ty: ValueType::Boolean,
        });
    }

    let mut prev = PlanStepId(0);

    for i in 0..depth {
        let input = PlanOperand::Result(prev);

        let operation = if branch {
            PlanOperation::Branch {
                guard: PlanOperand::Result(PlanStepId(1)),
                when_true: input,
                when_false: input,
            }
        } else {
            PlanOperation::Binary { op: BinaryOperator::Max, left: input, right: input }
        };

        prev = PlanStepId(steps.len());
        steps.push(PlanStep { source: ExpressionId(i as u64 + 3), operation, ty });
    }

    ExecutionPlan::from_parts(
        Box::new([]),
        steps.into_boxed_slice(),
        Box::new([PlanOutput { root: RootId(9), step: prev }]),
    )
    .unwrap()
}

#[test]
fn deep_shared_chain_uses_two_scalar_slots_and_no_recursive_descent() {
    let plan = chain(20_000, false);
    let verified = verify_bytecode(emit_bytecode(&plan, 20_002).unwrap()).unwrap();
    let code = verified.program();

    assert_eq!(code.instructions().len(), 20_002);
    assert_eq!(code.registers().rationals.scalars, 2);
    assert_eq!(code.registers().rationals.vectors, 0);
}

#[test]
fn budget_bounds_expansion_of_nested_shared_arms() {
    let plan = chain(64, true);

    assert!(matches!(
        emit_bytecode(&plan, 512),
        Err(BytecodeEmissionError::InstructionLimit { limit: 512, .. })
    ));
}

#[test]
#[ignore = "release measurement, run explicitly"]
fn measure_emission() {
    let fund = fund_plan();
    let small = chain(100, false);
    let large = chain(10_000, false);
    let guarded = chain(64, true);

    for (label, plan, limit, reps) in [
        ("fund", &fund, 1024, 10_000),
        ("chain 100", &small, 102, 2_000),
        ("chain 10000", &large, 10_002, 20),
        ("guarded limit", &guarded, 512, 500),
    ] {
        let first = emit_bytecode(plan, limit);

        if let Ok(code) = &first {
            println!(
                "{label}: {} instructions, {} bytes, {:?}",
                code.instructions().len(),
                code.allocated_bytes(),
                code.registers()
            );
        } else {
            assert!(matches!(first, Err(BytecodeEmissionError::InstructionLimit { .. })));
        }

        let run = |n| {
            let start = Instant::now();

            for _ in 0..n {
                let result = emit_bytecode(black_box(plan), limit);

                assert_eq!(result.is_ok(), first.is_ok());
                drop(black_box(result));
            }

            start.elapsed().as_secs_f64() * 1e9 / f64::from(n)
        };

        run(reps / 10);

        let mut samples = [0.; 7];

        for value in &mut samples {
            *value = run(reps);
        }

        samples.sort_by(f64::total_cmp);
        println!("{label} ns/call {samples:.1?}");
    }
}

#[test]
fn single_activation_binds_each_physical_column_once() {
    use millrace::{BytecodeBackend, Cell};
    use millrace_runtime::{Activation, SingleError};
    use std::collections::BTreeMap;

    let mut model = ModelBuilder::new();

    for id in [1, 2] {
        let binding = InputBinding::column(ColumnId(7), QuantityType::rational(Unit::Scalar));

        model.declare_input(InputId(id), InputIr::Direct(binding)).unwrap();
    }

    let sum = ExpressionIr::Binary {
        op: BinaryOperator::Add,
        left: input(1),
        right: input(2),
    };

    let plan = compile(model, &[sum], &[1]);
    let activation = Activation::prepare(&plan, &BytecodeBackend { instruction_limit: 1000 }).unwrap();
    let mut worker = activation.worker();
    let mut args = BTreeMap::from([(InputId(1), Cell::Int(3)), (InputId(2), Cell::Int(4))]);

    assert!(matches!(worker.evaluate(&args), Err(SingleError::Invalid(_))));
    args.remove(&InputId(2));
    assert!(matches!(worker.evaluate(&args), Err(SingleError::Missing(InputId(2)))));
    args.insert(InputId(2), Cell::Ratio(3.into()));
    assert_eq!(worker.evaluate(&args).unwrap()[&RootId(100)], Cell::Ratio(6.into()));
}
