//! Resolve a user-facing run length once, before preparation. Execution,
//! checkpoints and results continue to use an inclusive absolute tick.
use clap::Args;
use millrace_frontend::dynamics::deployment::Deployment;
use millrace_symbols::time::{Grid, Rational};
use std::str::FromStr;

#[derive(Args)]
pub struct Horizon {
    /// Total length from the scenario start, e.g. 5h, "5 hours" or 1.5d.
    /// Months and years require a source calendar. Use the same length on resume.
    #[arg(long = "for", value_name = "DURATION", conflicts_with = "through")]
    duration: Option<Duration>,
    /// Inclusive absolute final tick, including all batches at that tick.
    #[arg(long, value_name = "TICK")]
    through: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Duration {
    Seconds(Rational),
    Months(u32),
}

impl FromStr for Duration {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let invalid = "expected a positive duration such as 30m, 5h, '5 hours', 1.5d or 1y";
        let text = text.trim();
        let split = text.find(char::is_alphabetic).ok_or(invalid)?;

        let (amount, unit) = text.split_at(split);

        let amount = amount.trim_end();
        let unit = unit.trim_end();

        let (scale, multiplier) = match unit {
            "ns" | "nanosecond" | "nanoseconds" => (-9, 1),
            "us" | "µs" | "microsecond" | "microseconds" => (-6, 1),
            "ms" | "millisecond" | "milliseconds" => (-3, 1),
            "s" | "second" | "seconds" => (0, 1),
            "m" | "minute" | "minutes" => (0, 60),
            "h" | "hour" | "hours" => (0, 3600),
            "d" | "day" | "days" => (0, 86_400),
            "w" | "week" | "weeks" => (0, 604_800),
            "mo" | "month" | "months" | "y" | "year" | "years" => {
                let count = amount
                    .parse::<u32>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("months and years require a positive whole number")?;

                let months = if unit.starts_with('y') {
                    count.checked_mul(12).ok_or(invalid)?
                } else {
                    count
                };

                return Ok(Self::Months(months));
            }
            _ => return Err(invalid),
        };

        let seconds = Rational::from_decimal(amount, scale)
            .filter(|q| q.numerator() > 0)
            .and_then(|q| q.checked_mul(multiplier.into()).ok())
            .ok_or(invalid)?;

        Ok(Self::Seconds(seconds))
    }
}

#[derive(Debug)]
pub enum HorizonError {
    Missing,
    CalendarRequired,
    OutsideCalendar,
    Misaligned(u64),
    Overflow,
}

impl Horizon {
    pub fn specified(&self) -> bool {
        self.duration.is_some() || self.through.is_some()
    }

    pub fn deployment(&self, run: &Deployment) -> Result<u64, HorizonError> {
        if let Some(Duration::Months(count)) = self.duration {
            return run.through_months(count).ok_or(HorizonError::OutsideCalendar);
        }

        let scenario = &run.job.scenario;
        let end = self.external(scenario.start, scenario.ticks_per_second)?.unwrap_or(run.through);

        if end > run.through {
            return Err(HorizonError::OutsideCalendar);
        }

        Ok(end)
    }

    /// An omitted horizon is meaningful for a paired comparison, where
    /// the prepared observation grid supplies the first period end.
    pub fn external(&self, start: u64, hz: u64) -> Result<Option<u64>, HorizonError> {
        let seconds = match self.duration {
            None => return Ok(self.through),
            Some(Duration::Months(_)) => return Err(HorizonError::CalendarRequired),
            Some(Duration::Seconds(seconds)) => seconds,
        };

        if hz == 0 || !hz.is_multiple_of(seconds.denominator() as u64) {
            return Err(HorizonError::Misaligned(hz));
        }

        // [start, start + ticks) includes the start, even for a resumed run.
        let ticks = Rational::new(1, i64::try_from(hz).map_err(|_| HorizonError::Overflow)?)
            .ok()
            .and_then(Grid::new)
            .and_then(|grid| grid.ticks(seconds))
            .ok_or(HorizonError::Overflow)?;

        let end = start
            .checked_add(ticks - 1)
            .filter(|n| *n <= i64::MAX as u64)
            .ok_or(HorizonError::Overflow)?;

        Ok(Some(end))
    }
}
