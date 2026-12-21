use std::error::Error;

use millrace::{
    BinaryOp, Currency, Expression, ExpressionId, InputId, Model, NumberDomain, Operand,
    QuantityType, RootId, Unit, compile,
};

fn main() -> Result<(), Box<dyn Error>> {
    let target_b = InputId(42);
    let current_b = InputId(17);
    let adjustment_b = RootId(1);
    let sek = QuantityType {
        domain: NumberDomain::Rational,
        unit: Unit::Money(Currency::SEK),
    };

    let mut model = Model::new();
    model.bind(target_b, sek)?;
    model.bind(current_b, sek)?;
    let difference = ExpressionId(100);
    model.output(adjustment_b, difference)?;
    model.define(
        difference,
        Expression::binary(
            BinaryOp::Subtract,
            Operand::Input(target_b),
            Operand::Input(current_b),
        ),
    )?;
    let plan = compile(model.ir(), adjustment_b)?;

    println!("target_B - current_B");
    for input in plan.inputs() {
        println!("{input:?}");
    }
    for step in plan.steps() {
        println!("{step:?}");
    }
    Ok(())
}
