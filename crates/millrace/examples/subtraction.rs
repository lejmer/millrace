use std::error::Error;

use millrace::{
    BinaryOperator, Currency, ExpressionId, ExpressionIr, InputId, ModelBuilder, NumberDomain,
    OperandIr, QuantityType, RootId, Unit, compile_output,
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
    Ok(())
}
