//! Compile UTC calendar rules once to replay ticks, never at dispatch.
use super::{Call, Checked, E, Value, error};
use chrono::{Datelike, NaiveDate};
use std::collections::BTreeSet;

pub(super) struct Calendar {
    pub hz: u32,
    pub end: u64,
    year: i32,
    trading: Vec<u64>,
}

impl Calendar {
    pub fn new(call: &mut Call<'_>) -> Checked<Self> {
        let site = call.site;
        let invalid = || error(site, E::Domain);
        let year = call.take("year")?.integer::<i32>()?;
        let hz = call.take("hz")?.integer::<u32>()?;

        if !(1..=9999).contains(&year) || hz == 0 || !1_000_000_000u32.is_multiple_of(hz) {
            return Err(invalid());
        }

        let first = NaiveDate::from_ymd_opt(year, 1, 1).ok_or_else(invalid)?;

        let days = if first.leap_year() {
            366
        } else {
            365
        };

        let day_ticks = 86400 * u64::from(hz);
        let end = days * day_ticks;
        let mut closed = BTreeSet::new();

        if let Some(holidays) = call.optional("closed") {
            for holiday in holidays.elements()? {
                let mut date = holiday.call()?;

                if date.name != "Holiday" {
                    return Err(error(date.site, E::TypeMismatch));
                }

                let d = NaiveDate::from_ymd_opt(year, date.take("month")?.integer()?, date.take("day")?.integer()?)
                    .ok_or_else(|| error(date.site, E::Domain))?;

                if !closed.insert(d) {
                    return Err(error(date.site, E::Duplicate));
                }

                date.finish()?;
            }
        }

        let trading = first
            .iter_days()
            .take(days as usize)
            .filter(|d| d.weekday().number_from_monday() <= 5 && !closed.contains(d))
            .map(|d| u64::from(d.ordinal0()) * day_ticks)
            .collect();

        Ok(Self { year, hz, end, trading })
    }

    pub fn duration(&self, value: Value<'_>) -> Checked<u64> {
        let mut call = value.call()?;

        let nanos: u128 = match call.name {
            "Hours" => 3_600_000_000_000,
            "Minutes" => 60_000_000_000,
            "Seconds" => 1_000_000_000,
            "Milliseconds" => 1_000_000,
            "Microseconds" => 1000,
            "Nanoseconds" => 1,
            _ => return Err(error(call.site, E::Unknown)),
        };

        let amount = call.take("")?.integer::<u64>()?;

        call.finish()?;

        // The frequency divides one second exactly. Dividing first also keeps
        // the largest u64 hour literal within the u128 intermediate.
        let tick_ns = u128::from(1_000_000_000 / self.hz);
        let total_ns = u128::from(amount) * nanos;

        if !total_ns.is_multiple_of(tick_ns) {
            return Err(error(value.0, E::Domain));
        }

        (total_ns / tick_ns).try_into().map_err(|_| error(value.0, E::Domain))
    }

    fn at(&self, value: Value<'_>) -> Checked<u64> {
        Ok(value.minute()? * 60 * u64::from(self.hz))
    }

    pub fn sessions(&self, call: &mut Call<'_>) -> Checked<Vec<(u64, u64)>> {
        let open = self.at(call.take("open")?)?;
        let close = self.at(call.take("close")?)?;

        if open >= close {
            return Err(error(call.site, E::Domain));
        }

        Ok(self.trading.iter().map(|day| (day + open, day + close)).collect())
    }

    pub fn dates(&self, call: &mut Call<'_>, remaining: &mut usize) -> Checked<Vec<u64>> {
        let time = self.at(call.take("time")?)?;
        let site = call.site;
        let invalid = || error(site, E::Domain);
        let limit = || error(site, E::ResourceLimit);

        if call.name == "Monthly" {
            let day = call.take("day")?.integer()?;

            *remaining = remaining.checked_sub(12).ok_or_else(limit)?;

            return (1..=12)
                .map(|month| {
                    let d = NaiveDate::from_ymd_opt(self.year, month, day).ok_or_else(invalid)?;

                    Ok(u64::from(d.ordinal0()) * 86400 * u64::from(self.hz) + time)
                })
                .collect();
        }

        let (step, count) = if let Some(interval) = call.optional("interval") {
            let step = self.duration(interval)?;
            let stop = self.at(call.take("until")?)?;

            if step == 0 || stop <= time {
                return Err(invalid());
            }

            (step, (stop - time).div_ceil(step))
        } else {
            (0, 1)
        };

        // Bound the entire selection before collecting even one dense interval.
        let total = usize::try_from(count)
            .ok()
            .and_then(|n| n.checked_mul(self.trading.len()))
            .ok_or_else(limit)?;

        *remaining = remaining.checked_sub(total).ok_or_else(limit)?;

        let mut ticks = Vec::with_capacity(total);

        for &day in &self.trading {
            ticks.extend((0..count).map(|slot| day + time + step * slot));
        }

        Ok(ticks)
    }
}
