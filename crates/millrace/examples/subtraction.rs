use std::error::Error;

use millrace::{
    Currency, Expression, InputId, Model, NumberDomain, Operation, QuantityType, RootId, Unit,
    compile,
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
    model.define(
        adjustment_b,
        Expression::Subtract {
            left: target_b,
            right: current_b,
        },
    )?;
    let plan = compile(&model, adjustment_b)?;

    let Operation::Subtract {
        left,
        right,
        quantity,
    } = plan.operation();
    println!("{:?} = target_B - current_B", plan.root());
    println!("Subtract {left:?} - {right:?} -> {quantity:?}");
    println!("  {left:?} = {:?}", plan.inputs()[left.index()]);
    println!("  {right:?} = {:?}", plan.inputs()[right.index()]);
    Ok(())
}
