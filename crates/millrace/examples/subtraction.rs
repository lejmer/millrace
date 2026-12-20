use std::error::Error;

use millrace::{Currency, InputId, Model, NumberDomain, Operation, QuantityType, RootId, Unit};

fn main() -> Result<(), Box<dyn Error>> {
    let target_b = InputId(42);
    let current_b = InputId(17);
    let adjustment_b = RootId(1);
    let sek = QuantityType {
        domain: NumberDomain::Rational,
        unit: Unit::Money(Currency::SEK),
    };

    let mut model = Model::subtract(adjustment_b, target_b, current_b);
    model.bind(target_b, sek)?;
    model.bind(current_b, sek)?;
    let plan = model.compile()?;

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
