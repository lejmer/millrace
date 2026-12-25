mod scenario;

use millrace::dynamics::{Outcome, Run, Value, compile_scenario};
use scenario::{DEADLINE, funding};

fn main() {
    for (latency, batch) in [(60, 1), (120, 1), (120, 2)] {
        let plan = compile_scenario(funding(latency, batch)).unwrap();
        let mut run = Run::new(&plan).unwrap();

        run.advance(DEADLINE + 120, &mut ()).unwrap();

        for row in run.trace().iter() {
            if let Outcome::Record(Value::Money { minor, .. }) = row.outcome {
                println!(
                    "delay {latency}s, check batch {batch}, shortfall SEK {}",
                    (10000 - minor).max(0) / 100
                );
            }
        }

        assert_eq!(run.balances(), [3000, 15000, 6000]);
    }
}
