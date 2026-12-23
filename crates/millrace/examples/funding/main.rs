//! Scheduled facility exercise and exact recovery before approval.
#[path = "../replay/driver.rs"]
mod driver;
mod facility;
#[path = "../settlement/scenario.rs"]
pub mod scenario;
use facility::{DEBT, RESERVE, build, experiment, shortfall};
use scenario::{BUYER, C7, FUND, LEDGER, NOTICE, POLICY};
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    for (delay, priority, expected) in [(60, 1, 0), (120, 1, 4000), (120, 2, 0)] {
        let ir = build(delay, priority)?;
        let checkpoint = experiment(&ir, 1, |context| {
            let mut run = context.start(1, 0)?;
            while run.settlement().pending_draws().next().is_none() {
                if !driver::step(&mut run)? {
                    return Err("missing request".into());
                }
            }
            assert_eq!(run.settlement().pending_draws().count(), 1);
            assert_eq!(run.settlement().outstanding(DEBT), Some(0));
            Ok(run.checkpoint())
        })?;
        experiment(&ir, 64, |context| {
            let mut run = context.restore(&checkpoint, 128)?;
            let mut control = context.start(1, 128)?;
            while driver::step(&mut control)? {}
            let mut counts = (0, 0, 0);
            while driver::step(&mut run)? {
                let ledger = run.settlement();
                let batch = ledger.latest().unwrap();
                counts.0 += batch.draws().count();
                counts.1 += batch.outcomes().len();
                counts.2 += batch.inbox(POLICY, NOTICE).len();
                let balance = |account| ledger.balance(LEDGER, account).unwrap();
                assert_eq!(balance(FUND) + balance(RESERVE) + balance(BUYER), 24_000);
                assert_eq!(
                    balance(FUND) + ledger.outstanding(C7).unwrap()
                        - ledger.outstanding(DEBT).unwrap(),
                    11_000
                );
            }
            assert_eq!(counts, (1, 1, 1));
            assert_eq!(control.first_divergence(&run)?, None);
            assert_eq!(run.settlement().balance(LEDGER, FUND), Some(15000));
            assert_eq!(run.settlement().outstanding(DEBT), Some(4000));
            assert_eq!(shortfall(&run), Some(expected));
            println!(
                "Offer delay {delay}s, check batch {priority}, shortfall SEK {}, final fund cash SEK {}, debt SEK {}",
                shortfall(&run).unwrap() / 100,
                run.settlement().balance(LEDGER, FUND).unwrap() / 100,
                run.settlement().outstanding(DEBT).unwrap() / 100
            );
            Ok(())
        })?;
    }
    Ok(())
}
