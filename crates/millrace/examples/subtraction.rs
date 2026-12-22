use std::error::Error;

use millrace_backend::{
    Backend, BatchInputs, Column, Destination, InputColumn, OutputColumn, Selection, Target,
};
use millrace_numerics::Rational;
use millrace_vm::BytecodeBackend;

use millrace::{
    BinaryOperator, ColumnId, Currency, ExpressionId, ExpressionIr, InputId, InstanceId,
    ModelBuilder, NumberDomain, OperandIr, QuantityType, RootId, Unit, compile_output,
};

fn main() -> Result<(), Box<dyn Error>> {
    let target_b = InputId(42);
    let current_b = InputId(17);
    let adjustment_b = RootId(1);
    let sek = QuantityType {
        domain: NumberDomain::Rational,
        unit: Unit::Money(Currency::SEK),
    };

    let mut model = ModelBuilder::new();
    model.bind_quantity_column(target_b, sek)?;
    model.bind_quantity_column(current_b, sek)?;
    let difference = ExpressionId(100);
    model.declare_output(adjustment_b, difference)?;
    model.define_expression(
        difference,
        ExpressionIr::binary(
            BinaryOperator::Subtract,
            OperandIr::Input(target_b),
            OperandIr::Input(current_b),
        ),
    )?;
    let plan = compile_output(model.as_ir(), adjustment_b)?;

    println!("target_B - current_B");
    for input in plan.inputs() {
        println!("{input:?}");
    }
    for step in plan.steps() {
        println!("{step:?}");
    }
    let backend = BytecodeBackend {
        instruction_limit: 16,
    };
    let target = Target {
        max_lanes: 64.try_into()?,
    };
    let program = backend
        .prepare(&plan, target)
        .map_err(|error| format!("{error:?}"))?;
    let mut worker = program.create_worker();
    let inputs = BatchInputs {
        instances: &[InstanceId(8), InstanceId(12)],
        columns: &[
            InputColumn {
                id: ColumnId(target_b.0),
                values: Column::Integer(&[120, 55]),
            },
            InputColumn {
                id: ColumnId(current_b.0),
                values: Column::Integer(&[72, 60]),
            },
        ],
        selection: Selection::Dense { start: 0, count: 2 },
    };
    let mut adjustments = [Rational::from(0); 2];
    worker
        .evaluate(
            inputs,
            &mut [OutputColumn {
                root: adjustment_b,
                values: Destination::Rational(&mut adjustments),
            }],
        )
        .map_err(|error| format!("{error:?}"))?;
    assert_eq!(adjustments, [48.into(), (-5).into()]);
    println!("Verified VM adjustments in SEK {adjustments:?}");
    Ok(())
}
