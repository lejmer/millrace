//! Print one safe Rust module per linked kernel.
#[path = "rebalance/fund.rs"]
mod fund;
#[path = "rebalance/mandate.rs"]
mod mandate;

use millrace::{
    compile_outputs,
    native::generate,
    optimization::passes::{Through, optimize},
};

fn main() {
    let mut model = fund::build_model().unwrap();
    let plan = compile_outputs(model.as_ir(), &fund::OUTPUTS).unwrap();
    let optimized = optimize(&plan, Through::Share, 4096).unwrap();

    mandate::attach(&mut model, false).unwrap();

    let checked = compile_outputs(model.as_ir(), &fund::OUTPUTS).unwrap();

    for (name, p) in [
        ("fund", &plan),
        ("optimized", optimized.plan()),
        ("mandate", &checked),
    ] {
        println!("pub mod {name} {{\n{}}}", generate(p).unwrap())
    }
}
