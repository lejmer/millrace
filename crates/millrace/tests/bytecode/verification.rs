use std::hint::black_box;
use std::time::{Duration, Instant};

use millrace::{ExecutionPlan, PlanOperand, PlanOperation, PlanStepId};
use millrace_bytecode::{
    BytecodeConstants, BytecodeInstruction as Op, BytecodeOperand, BytecodeOutputSlot,
    BytecodeProgram, BytecodeRegister as Reg, BytecodeRegisters, BytecodeSource,
};
use millrace_bytecode_emitter::emit_bytecode;
use millrace_bytecode_verifier::{
    BytecodeVerificationError, BytecodeViolation as Violation, verify_bytecode,
};

use super::{binary, column, emission::chain, fund_plan, rebalance::fund_program};

struct Table {
    banks: BytecodeRegisters,
    pool: BytecodeConstants,
    code: Vec<Op>,
    sources: Vec<BytecodeSource>,
}

fn rebuild<'a>(raw: &BytecodeProgram<'a>, change: impl FnOnce(&mut Table)) -> BytecodeProgram<'a> {
    let mut table = Table {
        banks: raw.registers(),
        pool: BytecodeConstants {
            integers: raw.constants().integers.clone(),
            rationals: raw.constants().rationals.clone(),
            booleans: raw.constants().booleans.clone(),
        },
        code: raw.instructions().to_vec(),
        sources: raw.sources().to_vec(),
    };
    change(&mut table);
    BytecodeProgram::from_parts(
        raw.plan(),
        table.banks,
        table.pool,
        table.code.into(),
        table.sources.into(),
    )
    .unwrap()
}

fn reject(
    raw: &BytecodeProgram<'_>,
    change: impl FnOnce(&mut Table),
    pc: usize,
    reason: Violation,
) {
    let bad = rebuild(raw, change);
    let source = bad.sources().get(pc).copied();
    assert_eq!(
        verify_bytecode(bad).unwrap_err(),
        BytecodeVerificationError::Instruction {
            instruction: pc,
            source,
            reason,
        }
    );
}

#[test]
fn accepts_both_register_allocations_without_rewriting_tables() {
    let plan = fund_plan();
    for raw in [fund_program(&plan), emit_bytecode(&plan, 26).unwrap()] {
        let start = raw.instructions().as_ptr();
        let checked = verify_bytecode(raw).unwrap();
        assert_eq!(checked.max_branch_depth(), 1);
        assert_eq!(checked.program().instructions().as_ptr(), start);
    }
}

#[test]
fn checks_each_address_space_and_the_declared_domain_and_shape() {
    let plan = fund_plan();
    let raw = fund_program(&plan);
    reject(
        &raw,
        |t| t.banks.rationals.vectors = 0,
        0,
        Violation::RegisterOutOfBounds,
    );
    reject(
        &raw,
        |t| t.code[11] = Op::BeginIf(Reg::vector(u32::MAX).into()),
        11,
        Violation::RegisterOutOfBounds,
    );
    reject(
        &raw,
        |t| t.code[11] = Op::BeginIf(column(u32::MAX)),
        11,
        Violation::WrongInput,
    );
    reject(
        &raw,
        |t| t.code[11] = Op::BeginIf(column(0)),
        11,
        Violation::WrongInput,
    );
    reject(
        &raw,
        |t| t.pool.rationals = Box::new([]),
        4,
        Violation::ConstantOutOfBounds,
    );
    reject(
        &raw,
        |t| t.pool.rationals[0] = 1.into(),
        4,
        Violation::WrongInput,
    );
    reject(
        &raw,
        |t| t.code[0] = Op::MultiplyInteger(binary(Reg::vector(0), column(0), column(1))),
        0,
        Violation::WrongDomain,
    );
    reject(
        &raw,
        |t| t.code[0] = Op::MultiplyRational(binary(Reg::scalar(0), column(0), column(1))),
        0,
        Violation::WrongShape,
    );
    reject(
        &raw,
        |t| {
            t.code[10] = Op::StoreRational {
                output: BytecodeOutputSlot(3),
                value: Reg::vector(9).into(),
            }
        },
        10,
        Violation::WrongOutput,
    );
}

#[test]
fn validates_steps_demands_and_exact_output_sequence() {
    let plan = fund_plan();
    let raw = fund_program(&plan);
    reject(
        &raw,
        |t| t.sources[0].step = PlanStepId(1),
        0,
        Violation::WrongSource,
    );
    reject(
        &raw,
        |t| t.sources[0].demand = BytecodeOutputSlot(2),
        0,
        Violation::WrongSource,
    );
    reject(
        &raw,
        |t| t.code[0] = Op::AddRational(binary(Reg::vector(0), column(0), column(1))),
        0,
        Violation::WrongOperation,
    );
    reject(
        &raw,
        |t| {
            t.code.swap(11, 16);
            t.sources.swap(11, 16);
        },
        11,
        Violation::WrongSource,
    );
    reject(
        &raw,
        |t| {
            t.code.push(t.code[25]);
            t.sources.push(t.sources[25]);
        },
        26,
        Violation::TrailingInstruction,
    );
    for end in 0..raw.instructions().len() {
        reject(
            &raw,
            |t| {
                t.code.truncate(end);
                t.sources.truncate(end);
            },
            end,
            Violation::UnexpectedEnd,
        );
    }
}

#[test]
fn scopes_require_complementary_writes_and_balanced_markers() {
    let plan = fund_plan();
    let raw = fund_program(&plan);
    for (pc, op) in [(11, Op::Else), (19, Op::EndIf), (22, Op::Else)] {
        reject(&raw, |t| t.code[pc] = op, pc, Violation::InvalidScope);
    }
    reject(
        &raw,
        |t| {
            t.code.remove(21);
            t.sources.remove(21);
        },
        21,
        Violation::IncompleteMerge,
    );
    reject(
        &raw,
        |t| {
            t.code[21] = Op::CopyInteger {
                destination: Reg::vector(2),
                value: Reg::scalar(0).into(),
            }
        },
        22,
        Violation::IncompleteMerge,
    );
    reject(
        &raw,
        |t| {
            t.banks.integers.scalars = 2;
            t.code[18] = Op::CopyInteger {
                destination: Reg::scalar(1),
                value: Reg::vector(0).into(),
            };
            t.code[21] = Op::CopyInteger {
                destination: Reg::scalar(1),
                value: Reg::scalar(0).into(),
            };
        },
        22,
        Violation::WrongShape,
    );
    // The true arm's floor is unavailable in the false arm and after the join.
    reject(
        &raw,
        |t| {
            t.code[21] = Op::CopyInteger {
                destination: Reg::vector(1),
                value: Reg::vector(0).into(),
            }
        },
        21,
        Violation::InvalidRead,
    );
    reject(
        &raw,
        |t| {
            t.code[23] = Op::StoreInteger {
                output: BytecodeOutputSlot(1),
                value: Reg::vector(0).into(),
            }
        },
        23,
        Violation::InvalidRead,
    );
}

#[test]
fn same_slot_and_domain_do_not_prove_the_required_definition_survived() {
    let plan = fund_plan();
    let raw = fund_program(&plan);
    // Replace q3 before its next use at instruction 8. The intervening
    // consumer at instruction 6 still reads the correct replacement.
    reject(
        &raw,
        |t| {
            t.code[5] = Op::AddRational(binary(Reg::vector(3), Reg::vector(2), Reg::vector(4)));
            t.code[6] = Op::AddRational(binary(
                Reg::vector(6),
                Reg::vector(3),
                BytecodeOperand::Constant(0),
            ));
        },
        8,
        Violation::InvalidRead,
    );
    reject(
        &raw,
        |t| t.code[1] = Op::MultiplyRational(binary(Reg::vector(0), Reg::vector(0), column(2))),
        1,
        Violation::AliasedDestination,
    );
    reject(
        &raw,
        |t| {
            t.banks.rationals.vectors = u32::MAX;
            t.code[1] =
                Op::MultiplyRational(binary(Reg::vector(1), Reg::vector(u32::MAX - 1), column(2)));
        },
        1,
        Violation::InvalidRead,
    );
}

#[test]
fn shared_arms_use_an_explicit_stack_and_stop_at_truncation() {
    let plan = chain(10, true);
    let checked = verify_bytecode(emit_bytecode(&plan, 10_000).unwrap()).unwrap();
    assert_eq!(checked.max_branch_depth(), 10);
    let deep = chain(20_000, true);
    // One arm always reuses the dominating literal. The other descends
    // through all 20,000 branches without exponential expansion.
    let mut steps = deep.steps().to_vec();
    for step in &mut steps {
        if let PlanOperation::Branch { when_false, .. } = &mut step.operation {
            *when_false = PlanOperand::Result(PlanStepId(0));
        }
    }
    let linear =
        ExecutionPlan::from_parts(Box::new([]), steps.into(), deep.outputs().into()).unwrap();
    let nested = verify_bytecode(emit_bytecode(&linear, 100_003).unwrap()).unwrap();
    assert_eq!(nested.max_branch_depth(), 20_000);

    let short = BytecodeProgram::from_parts(
        &deep,
        BytecodeRegisters::default(),
        BytecodeConstants::default(),
        Box::new([]),
        Box::new([]),
    )
    .unwrap();
    reject(&short, |_| {}, 0, Violation::UnexpectedEnd);
}

#[test]
#[ignore = "release measurement, run explicitly"]
fn measure_verification() {
    fn measure(label: &str, plan: &ExecutionPlan, reps: u32) {
        let raw = emit_bytecode(plan, 20_000).unwrap();
        let run = |n| {
            let mut duration = Duration::ZERO;
            for _ in 0..n {
                let input = rebuild(&raw, |_| {});
                let start = Instant::now();
                let result = verify_bytecode(black_box(input)).unwrap();
                duration += start.elapsed();
                drop(black_box(result));
            }
            duration.as_secs_f64() * 1e9 / f64::from(n)
        };
        run(reps / 10);
        let mut samples = [0.; 7];
        for value in &mut samples {
            *value = run(reps);
        }
        samples.sort_by(f64::total_cmp);
        println!(
            "{label} {} instructions ns/call {samples:.1?}",
            raw.instructions().len()
        );
    }
    measure("fund", &fund_plan(), 10_000);
    measure("chain 100", &chain(100, false), 2_000);
    measure("chain 10000", &chain(10_000, false), 20);
    measure("shared branches", &chain(10, true), 50);
}

#[test]
fn requirement_cannot_be_removed_retargeted_or_given_a_different_operand() {
    use millrace::{
        AssumptionId, AssumptionRef, Comparison, PlanInputSlot, RequirementCondition,
        RequirementPlan,
    };
    let plan = fund_plan();
    let input = |id| {
        PlanOperand::Input(PlanInputSlot(
            plan.inputs().iter().position(|v| v.id == id).unwrap(),
        ))
    };
    let condition = RequirementCondition::Check {
        guard: Some(input(super::fund::OPEN)),
        left: input(super::fund::WEIGHT_A),
        op: Comparison::Less,
        right: Some(input(super::fund::WEIGHT_B)),
    };
    let plan = plan
        .with_requirements(Box::new([RequirementPlan {
            reference: AssumptionRef {
                id: AssumptionId(120),
                revision: 1,
            },
            output: 0,
            condition,
            static_only: false,
        }]))
        .unwrap();
    let raw = emit_bytecode(&plan, 100).unwrap();
    let pc = raw
        .instructions()
        .iter()
        .position(|op| matches!(op, Op::RequireRational(..)))
        .unwrap();
    assert!(
        verify_bytecode(rebuild(&raw, |t| {
            t.code.remove(pc);
            t.sources.remove(pc);
        }))
        .is_err()
    );
    reject(
        &raw,
        |t| {
            let Op::RequireRational(i, ..) = &mut t.code[pc] else {
                unreachable!()
            };
            *i = 1;
        },
        pc,
        Violation::WrongOperation,
    );
    assert!(
        verify_bytecode(rebuild(&raw, |t| {
            let Op::RequireRational(_, a, b) = &mut t.code[pc] else {
                unreachable!()
            };
            *a = *b;
        }))
        .is_err()
    );
    verify_bytecode(raw).unwrap();
}
