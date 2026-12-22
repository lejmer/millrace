use std::hint::black_box;
use std::num::NonZeroUsize;
use std::time::Instant;

use millrace::{BindingSource, ExecutionPlan, PlanOperand, PlanOperation};
use millrace_bytecode::BytecodeInstruction::{
    AddRational, BeginIf, CopyInteger, CopyRational, DivideRational, Else, EndIf, FloorRational,
    IntegerToRational, MaxRational, MultiplyInteger, MultiplyRational, StoreInteger, StoreRational,
    SubtractRational,
};
use millrace_bytecode::{
    BytecodeBank, BytecodeConstants, BytecodeInstruction, BytecodeOperand, BytecodeOutputSlot,
    BytecodeProgram, BytecodeRegister, BytecodeRegisters, BytecodeShape, BytecodeSource,
};
use millrace_bytecode_emitter::{BytecodeEmissionError, emit_bytecode};
use millrace_numerics::Rational;

use super::{binary, column, fund, fund_plan, program};

/// A deliberately unoptimised table. Each row names the source step,
/// demanding output and instruction. No register allocation is assumed.
pub(super) fn fund_program(plan: &ExecutionPlan) -> BytecodeProgram<'_> {
    let q = BytecodeRegister::<Rational>::vector;
    let i = BytecodeRegister::<i64>::vector;
    let zero_money = BytecodeRegister::<Rational>::scalar(0);
    let zero_lots = BytecodeRegister::<i64>::scalar(0);
    let [wealth, weight_a, return_a, weight_b] = [column(0), column(1), column(2), column(3)];
    let open = column(4);
    let price = column(5);
    let grid = column(6);
    let zero = BytecodeOperand::Constant(0);
    let adjustment = BytecodeOutputSlot(0);
    let lots = BytecodeOutputSlot(1);
    let shares = BytecodeOutputSlot(2);

    let registers = BytecodeRegisters {
        integers: BytecodeBank {
            scalars: 1,
            vectors: 3,
        },
        rationals: BytecodeBank {
            scalars: 1,
            vectors: 14,
        },
        booleans: BytecodeBank::default(),
    };
    let constants = BytecodeConstants {
        integers: Box::new([0]),
        rationals: Box::new([0.into()]),
        booleans: Box::new([]),
    };

    program(
        plan,
        registers,
        constants,
        &[
            (0, 0, MultiplyRational(binary(q(0), wealth, weight_a))),
            (1, 0, MultiplyRational(binary(q(1), q(0), return_a))),
            (2, 0, AddRational(binary(q(2), wealth, q(1)))),
            (3, 0, MultiplyRational(binary(q(3), wealth, weight_b))),
            (4, 0, MultiplyRational(binary(q(4), q(3), zero))),
            (5, 0, AddRational(binary(q(5), q(2), q(4)))),
            (6, 0, AddRational(binary(q(6), q(5), zero))),
            (7, 0, MultiplyRational(binary(q(7), q(6), weight_b))),
            (8, 0, AddRational(binary(q(8), q(3), q(4)))),
            (9, 0, SubtractRational(binary(q(9), q(7), q(8)))),
            (
                9,
                0,
                StoreRational {
                    output: adjustment,
                    value: q(9).into(),
                },
            ),
            (16, 1, BeginIf(open)),
            (
                10,
                1,
                CopyRational {
                    destination: zero_money,
                    value: zero,
                },
            ),
            (11, 1, MaxRational(binary(q(10), zero_money, q(9)))),
            (
                12,
                1,
                IntegerToRational {
                    destination: q(11),
                    value: grid,
                },
            ),
            (12, 1, MultiplyRational(binary(q(12), price, q(11)))),
            (13, 1, DivideRational(binary(q(13), q(10), q(12)))),
            (
                14,
                1,
                FloorRational {
                    destination: i(0),
                    value: q(13).into(),
                },
            ),
            (
                16,
                1,
                CopyInteger {
                    destination: i(1),
                    value: i(0).into(),
                },
            ),
            (16, 1, Else),
            (
                15,
                1,
                CopyInteger {
                    destination: zero_lots,
                    value: BytecodeOperand::Constant(0),
                },
            ),
            (
                16,
                1,
                CopyInteger {
                    destination: i(1),
                    value: zero_lots.into(),
                },
            ),
            (16, 1, EndIf),
            (
                16,
                1,
                StoreInteger {
                    output: lots,
                    value: i(1).into(),
                },
            ),
            (17, 2, MultiplyInteger(binary(i(2), i(1), grid))),
            (
                17,
                2,
                StoreInteger {
                    output: shares,
                    value: i(2).into(),
                },
            ),
        ],
    )
}

#[test]
fn fund_table_preserves_all_steps_the_venue_guard_and_each_output_use() {
    let plan = fund_plan();
    let code = fund_program(&plan);
    let columns: Vec<_> = plan
        .inputs()
        .iter()
        .filter_map(|input| {
            if let BindingSource::Column(_) = input.binding.source {
                return Some(input.id);
            }
            None
        })
        .collect();
    assert_eq!(
        columns,
        [
            fund::WEALTH,
            fund::WEIGHT_A,
            fund::RETURN_A,
            fund::WEIGHT_B,
            fund::OPEN,
            fund::PRICE,
            fund::LOT_SIZE
        ]
    );
    let mut seen = vec![false; plan.steps().len()];
    let mut stored = Vec::new();
    let mut inside_true_arm = false;
    for (&instruction, &source) in code.instructions().iter().zip(code.sources()) {
        seen[source.step.index()] = true;
        let step = code.plan().steps()[source.step.index()];
        let demand = code.plan().outputs()[source.demand.0 as usize];
        match instruction {
            StoreInteger { output, .. } | StoreRational { output, .. } => {
                assert_eq!(source.demand, output);
                assert_eq!(source.step, demand.step);
                stored.push((demand.root, step.source));
            }
            BeginIf(guard) => {
                assert_eq!(guard, column(4));
                let PlanOperation::Branch {
                    guard: PlanOperand::Input(slot),
                    ..
                } = step.operation
                else {
                    panic!("expected venue guard");
                };
                let input = plan.inputs()[slot.index()];
                assert_eq!(input.id, fund::OPEN);
                assert!(input.assumption.is_some());
                inside_true_arm = true;
            }
            Else => inside_true_arm = false,
            IntegerToRational { .. } => {
                assert_eq!(step.source, fund::COST);
                assert!(inside_true_arm);
            }
            DivideRational(_) | FloorRational { .. } => assert!(inside_true_arm),
            MaxRational(args) => {
                assert_eq!(args.left.shape(), BytecodeShape::Scalar);
                assert_eq!(args.right.shape(), BytecodeShape::Vector);
            }
            _ => {}
        }
    }
    assert!(seen.into_iter().all(|used| used));
    assert_eq!(
        stored,
        [
            (fund::OUTPUTS[0], fund::ADJUSTMENT),
            (fund::OUTPUTS[1], fund::LOTS),
            (fund::OUTPUTS[2], fund::SHARES),
        ]
    );
}

#[test]
fn emitted_fund_keeps_the_hand_written_schedule_with_fewer_vector_slots() {
    let plan = fund_plan();
    let reference = fund_program(&plan);
    let count = reference.instructions().len();
    let code = emit_bytecode(&plan, count).unwrap();
    assert_eq!(code.sources(), reference.sources());
    assert_eq!(code.constants(), reference.constants());
    for (actual, expected) in code.instructions().iter().zip(reference.instructions()) {
        assert_eq!(
            std::mem::discriminant(actual),
            std::mem::discriminant(expected)
        );
    }
    assert_eq!(
        code.instructions(),
        emit_bytecode(&plan, count).unwrap().instructions()
    );
    assert!(code.registers().integers.vectors <= 2);
    assert!(code.registers().rationals.vectors <= 4);
    for width in [1, 64, 128, 256, 512, 1024] {
        let lanes = NonZeroUsize::new(width).unwrap();
        let original = reference.registers().payload_bytes(lanes).unwrap();
        let emitted = code.registers().payload_bytes(lanes).unwrap();
        assert_eq!(original, 24 + 248 * width);
        assert!(emitted <= 24 + 80 * width);
    }
    assert_eq!(
        emit_bytecode(&plan, count - 1).unwrap_err(),
        BytecodeEmissionError::InstructionLimit {
            limit: count - 1,
            source: reference.sources()[count - 1]
        }
    );
}

#[test]
#[ignore = "release measurement, run explicitly"]
fn measure_tables() {
    let plan = fund_plan();
    let code = fund_program(&plan);
    for (pc, (op, source)) in code.instructions().iter().zip(code.sources()).enumerate() {
        let expression = plan.steps()[source.step.index()].source;
        let root = plan.outputs()[source.demand.0 as usize].root;
        println!("{pc:02} {expression:?} {root:?} {op:?}");
    }
    println!(
        "{} instructions, {} bytes/inst, {} bytes/source, {} bytes/program, {} bytes in tables",
        code.instructions().len(),
        size_of::<BytecodeInstruction>(),
        size_of::<BytecodeSource>(),
        size_of::<BytecodeProgram<'_>>(),
        code.allocated_bytes()
    );
    for width in [64, 128, 256, 512, 1024] {
        let bytes = code
            .registers()
            .payload_bytes(NonZeroUsize::new(width).unwrap())
            .unwrap();
        println!("width {width}: {bytes} bytes in register banks");
    }
    let measure = |count| {
        let start = Instant::now();
        for _ in 0..count {
            black_box(fund_program(black_box(&plan)));
        }
        start.elapsed().as_secs_f64() * 1e9 / f64::from(count)
    };
    measure(10_000);
    let mut samples = [0.; 7];
    for ns in &mut samples {
        *ns = measure(100_000);
    }
    samples.sort_by(f64::total_cmp);
    println!("construct and drop, ns per table {samples:.1?}");
}
