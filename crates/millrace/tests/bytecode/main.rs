//! Hand-authored bytecode fixtures and structural checks of emitted programs.
#[path = "../../examples/rebalance/fund.rs"]
mod fund;

mod emission;
mod guards;
mod rebalance;
mod verification;

use millrace::{ExecutionPlan, PlanStepId, compile_outputs};
use millrace_bytecode::{
    BytecodeBinary, BytecodeColumnSlot, BytecodeConstants, BytecodeInstruction, BytecodeOperand,
    BytecodeOutputSlot, BytecodeProgram, BytecodeProgramError, BytecodeRegister, BytecodeRegisters,
    BytecodeSource,
};

fn fund_plan() -> ExecutionPlan {
    let model = fund::build_model().unwrap();
    compile_outputs(model.as_ir(), &fund::OUTPUTS).unwrap()
}

#[test]
fn broken_source_references_are_rejected_before_inspection() {
    let plan = fund_plan();
    let error = |sources: &[BytecodeSource]| {
        BytecodeProgram::from_parts(
            &plan,
            BytecodeRegisters::default(),
            BytecodeConstants::default(),
            Box::new([BytecodeInstruction::BeginIf(column(4))]),
            sources.into(),
        )
        .unwrap_err()
    };
    assert_eq!(
        error(&[]),
        BytecodeProgramError::SourceCount {
            instructions: 1,
            sources: 0
        }
    );
    let missing_step = PlanStepId(plan.steps().len());
    assert_eq!(
        error(&[BytecodeSource {
            step: missing_step,
            demand: BytecodeOutputSlot(0)
        }]),
        BytecodeProgramError::MissingStep {
            instruction: 0,
            step: missing_step
        }
    );
    let missing_output = BytecodeOutputSlot(plan.outputs().len().try_into().unwrap());
    assert_eq!(
        error(&[BytecodeSource {
            step: plan.outputs()[0].step,
            demand: missing_output
        }]),
        BytecodeProgramError::MissingOutput {
            instruction: 0,
            demand: missing_output
        }
    );
}

fn column<T>(index: u32) -> BytecodeOperand<T> {
    BytecodeOperand::Column(BytecodeColumnSlot(index))
}

fn binary<T, U>(
    destination: BytecodeRegister<U>,
    left: impl Into<BytecodeOperand<T>>,
    right: impl Into<BytecodeOperand<T>>,
) -> BytecodeBinary<T, U> {
    BytecodeBinary {
        destination,
        left: left.into(),
        right: right.into(),
    }
}

fn program<'p>(
    plan: &'p ExecutionPlan,
    registers: BytecodeRegisters,
    constants: BytecodeConstants,
    rows: &[(usize, u32, BytecodeInstruction)],
) -> BytecodeProgram<'p> {
    let sources = rows
        .iter()
        .map(|&(step, demand, _)| BytecodeSource {
            step: PlanStepId(step),
            demand: BytecodeOutputSlot(demand),
        })
        .collect();
    let code = rows
        .iter()
        .map(|&(_, _, instruction)| instruction)
        .collect();
    BytecodeProgram::from_parts(plan, registers, constants, code, sources).unwrap()
}
