use millrace::{
    BinaryOperator, ExpressionId, ExpressionIr, InputId, ModelBuilder, OperandIr, QuantityType,
    RootId, Unit, compile_outputs,
};
use millrace_bytecode::BytecodeInstruction::{
    BeginIf, CopyRational, DivideRational, Else, EndIf, GreaterRational, StoreBoolean,
    StoreRational,
};
use millrace_bytecode::{
    BytecodeBank, BytecodeConstants, BytecodeOutputSlot, BytecodeRegister, BytecodeRegisters,
};
use millrace_numerics::Rational;

use super::{binary, column, program};

#[test]
fn nested_masks_keep_a_shared_predicate_and_its_two_output_identities() {
    // The first and last roots both request x > 0. The middle root is
    // if x > 0 { if y > 0 { x/y } else { 0 } } else { 0 }.
    let mut model = ModelBuilder::new();
    let ty = QuantityType::rational(Unit::Scalar);
    for id in [InputId(10), InputId(20)] {
        model.bind_quantity_column(id, ty).unwrap();
    }
    let x = OperandIr::Input(InputId(10));
    let y = OperandIr::Input(InputId(20));
    let result = |i| OperandIr::Expression(ExpressionId(i));
    for (id, expr) in [
        (1, ExpressionIr::Zero(ty)),
        (
            2,
            ExpressionIr::binary(BinaryOperator::Greater, x, result(1)),
        ),
        (
            3,
            ExpressionIr::binary(BinaryOperator::Greater, y, result(1)),
        ),
        (4, ExpressionIr::binary(BinaryOperator::Divide, x, y)),
        (
            5,
            ExpressionIr::If {
                guard: result(3),
                when_true: result(4),
                when_false: result(1),
            },
        ),
        (
            6,
            ExpressionIr::If {
                guard: result(2),
                when_true: result(5),
                when_false: result(1),
            },
        ),
    ] {
        model.define_expression(ExpressionId(id), expr).unwrap();
    }
    let roots = [RootId(90), RootId(72), RootId(91)];
    for (root, id) in roots.into_iter().zip([2, 6, 2]) {
        model.declare_output(root, ExpressionId(id)).unwrap();
    }
    let plan = compile_outputs(model.as_ir(), &roots).unwrap();
    let registers = BytecodeRegisters {
        rationals: BytecodeBank {
            scalars: 1,
            vectors: 2,
        },
        booleans: BytecodeBank {
            scalars: 0,
            vectors: 2,
        },
        ..Default::default()
    };
    let constants = BytecodeConstants {
        rationals: Box::new([0.into()]),
        ..Default::default()
    };
    let zero = BytecodeRegister::<Rational>::scalar(0);
    let inner = BytecodeRegister::<Rational>::vector(0);
    let outer = BytecodeRegister::<Rational>::vector(1);
    let positive_x = BytecodeRegister::<bool>::vector(0);
    let positive_y = BytecodeRegister::<bool>::vector(1);
    let code = program(
        &plan,
        registers,
        constants,
        &[
            (
                0,
                0,
                CopyRational {
                    destination: zero,
                    value: millrace_bytecode::BytecodeOperand::Constant(0),
                },
            ),
            (1, 0, GreaterRational(binary(positive_x, column(0), zero))),
            (
                1,
                0,
                StoreBoolean {
                    output: BytecodeOutputSlot(0),
                    value: positive_x.into(),
                },
            ),
            (5, 1, BeginIf(positive_x.into())),
            (2, 1, GreaterRational(binary(positive_y, column(1), zero))),
            (4, 1, BeginIf(positive_y.into())),
            (3, 1, DivideRational(binary(inner, column(0), column(1)))),
            (4, 1, Else),
            (
                4,
                1,
                CopyRational {
                    destination: inner,
                    value: zero.into(),
                },
            ),
            (4, 1, EndIf),
            (
                5,
                1,
                CopyRational {
                    destination: outer,
                    value: inner.into(),
                },
            ),
            (5, 1, Else),
            (
                5,
                1,
                CopyRational {
                    destination: outer,
                    value: zero.into(),
                },
            ),
            (5, 1, EndIf),
            (
                5,
                1,
                StoreRational {
                    output: BytecodeOutputSlot(1),
                    value: outer.into(),
                },
            ),
            (
                1,
                2,
                StoreBoolean {
                    output: BytecodeOutputSlot(2),
                    value: positive_x.into(),
                },
            ),
        ],
    );
    check_nested_guards(&code, roots);
    let emitted = millrace_bytecode_emitter::emit_bytecode(&plan, 32).unwrap();
    check_nested_guards(&emitted, roots);
    // The outer predicate survives two nested branches for its second store.
    assert_eq!(emitted.registers().booleans.vectors, 2);
    let stored: Vec<_> = emitted
        .instructions()
        .iter()
        .filter_map(|instruction| {
            if let StoreBoolean { value, .. } = instruction {
                return Some(*value);
            }
            None
        })
        .collect();
    assert_eq!(stored, [positive_x.into(), positive_x.into()]);
    for raw in [code, emitted] {
        let checked = millrace_bytecode_verifier::verify_bytecode(raw).unwrap();
        assert_eq!(checked.max_branch_depth(), 2);
    }
}

fn check_nested_guards(code: &millrace_bytecode::BytecodeProgram<'_>, roots: [RootId; 3]) {
    let plan = code.plan();
    let mut stack = Vec::new();
    let mut uses = Vec::new();
    for (&instruction, &source) in code.instructions().iter().zip(code.sources()) {
        let expr = plan.steps()[source.step.index()].source;
        match instruction {
            BeginIf(_) => stack.push((expr, true)),
            Else => {
                assert_eq!(stack.last(), Some(&(expr, true)));
                stack.last_mut().unwrap().1 = false;
            }
            EndIf => assert_eq!(stack.pop(), Some((expr, false))),
            DivideRational(_) => {
                assert_eq!(expr, ExpressionId(4));
                assert_eq!(stack, [(ExpressionId(6), true), (ExpressionId(5), true)]);
            }
            StoreBoolean { output, .. } | StoreRational { output, .. } => {
                assert!(stack.is_empty());
                assert_eq!(source.demand, output);
                uses.push((expr, plan.outputs()[output.0 as usize].root));
            }
            _ => {}
        }
    }
    assert_eq!(
        uses,
        [
            (ExpressionId(2), roots[0]),
            (ExpressionId(6), roots[1]),
            (ExpressionId(2), roots[2])
        ]
    );
}
