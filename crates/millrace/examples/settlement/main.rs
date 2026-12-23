//! Settle C7 and inspect the consequences of changing its timing.
mod scenario;

use millrace::LogicalInstant;
use scenario::{DEADLINE, Timing, evaluate};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("C7 settlement in SEK (opening buyer 80, fund 60, unpaid 50)");
    for (label, second, batch, check_batch) in [
        ("15:59", DEADLINE - 60, 0, 1),
        ("16:00 before check", DEADLINE, 0, 1),
        ("16:00 same batch", DEADLINE, 0, 0),
        ("16:00 after check", DEADLINE, 1, 0),
        ("16:01", DEADLINE + 60, 0, 1),
    ] {
        let result = evaluate(Timing {
            settlement: LogicalInstant { second, batch },
            check_batch,
            notice: LogicalInstant {
                second: DEADLINE + 120,
                batch: 0,
            },
        })?;
        let t = result.notice_at.second;
        println!(
            "{label:<20}  shortfall {:>2}  closing buyer {} fund {} unpaid {}  policy notice {:02}:{:02}",
            result.shortfall_ore / 100,
            result.buyer_ore / 100,
            result.fund_ore / 100,
            result.outstanding_ore / 100,
            t / 3600,
            t / 60 % 60
        );
    }
    Ok(())
}
