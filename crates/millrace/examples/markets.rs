#[path = "markets/scenario.rs"]
mod scenario;

use millrace::dynamics::{Run, compile_scenario};
use millrace::market::MarketOpIr;
use scenario::{exchange, instruction, order, system};

fn main() {
    let mut s = exchange();

    s.market.problems.push(system());
    s.market.venues[0].auction = Some(0);
    instruction(&mut s, 1, 1, order(1, 1, 5, 96));
    instruction(&mut s, 1, 2, order(2, 0, 4, 96));
    instruction(&mut s, 1, 0, order(0, 2, 8, 98));
    instruction(&mut s, 1, 3, MarketOpIr::Solve { problem: 0 });

    let plan = compile_scenario(s).unwrap();
    let mut run = Run::new(&plan).unwrap();

    run.advance(3, &mut ()).unwrap();
    assert_eq!(run.market().solution(0), Some([97, 6].as_slice()));
    assert_eq!(run.balances(), [9412, 194, 388, 6, 10000]);
    println!("Clearing price and volume {:?}", run.market().solution(0).unwrap());

    for event in &run.market().events {
        println!("{event:?}")
    }

    println!("Closing balances {:?}", run.balances());
}
