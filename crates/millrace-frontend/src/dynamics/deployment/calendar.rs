//! Compile UTC calendar rules once to replay ticks, never at dispatch.
use super::{Call, Checked, E, Index, Value, Workspace, deployment, error};
use chrono::{Datelike, NaiveDate};
use millrace_expression_ir::routine::Data;
use millrace_numerics::{Number, Rational};
use millrace_source::SourceSpan;
use millrace_symbols::{Type, time::Grid};
use millrace_syntax::Kind;
use std::collections::{BTreeMap, BTreeSet};

fn elapsed(index: &Index, module: &str, value: Value<'_>) -> Checked<Rational> {
    let n = value.0;
    let ir = millrace_binder::routine::closed(index, module, n, None)?;

    if ir.entries[ir.roots[0].1].result == Type::duration()
        && let Data::Num(Number::Ratio(q)) = crate::procedure::evaluate(&ir, n.significant_span())?
    {
        return Ok(q);
    }

    Err(error(n, E::TypeMismatch))
}

pub(super) struct Calendar {
    durations: BTreeMap<SourceSpan, Rational>,
    grid: Grid,
    pub hz: u32,
    pub end: u64,
    pub(super) first: NaiveDate,
    trading: Vec<u64>,
}

impl Calendar {
    pub fn new<'a>(
        workspace: &Workspace,
        index: &Index,
        module: &str,
        call: &mut Call<'a>,
        definition: &deployment::Definition<'a>,
    ) -> Checked<Self> {
        let site = call.site;
        let invalid = || error(site, E::Domain);
        let year = call.take("year")?.integer::<i32>()?;
        let mut durations = BTreeMap::new();

        // Evaluate each duration once. Derive alignment only from declared
        // terms, never from rows, selected deliveries or realised draws.
        let mut collect = |arg: Value<'_>| -> Checked<()> {
            durations.insert(arg.0.span(), elapsed(index, module, arg)?);

            Ok(())
        };

        collect(call.get("period")?)?;

        for binding in definition.bindings.values().copied() {
            let mut fields = binding.call()?;

            let terms: &[&str] = match fields.name {
                "Workshop" => &["period"],
                "OrderBook" => &["settlement", "latency"],
                "Monthly" | "TradingDays" => &["interval"],
                _ => continue,
            };

            for name in terms {
                if let Some(value) = fields.optional(name) {
                    collect(value)?;
                }
            }
        }

        // Deployment plans also address whole seconds through their u32
        // frequency, even if a particular calendar only uses whole days.
        let grid = if let Some(step) = call.optional("granularity") {
            Grid::new(elapsed(index, module, step)?).ok_or_else(|| error(step.0, E::Domain))?
        } else {
            let alignment = scenario_alignment(workspace, index, module, definition)?;

            Grid::infer(durations.values().copied().chain([alignment.step()])).ok_or_else(invalid)?
        };

        let hz = grid.ticks(1.into()).and_then(|v| u32::try_from(v).ok()).ok_or_else(invalid)?;

        if !(1..=9999).contains(&year) {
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

        Ok(Self { durations, grid, first, hz, end, trading })
    }

    pub fn duration(&self, value: Value<'_>) -> Checked<u64> {
        let seconds = *self.durations.get(&value.0.span()).ok_or_else(|| error(value.0, E::Missing))?;

        self.grid.ticks(seconds).ok_or_else(|| error(value.0, E::Domain))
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
                    let d = NaiveDate::from_ymd_opt(self.first.year(), month, day).ok_or_else(invalid)?;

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

/// Query the scenario before expanding rosters. Inspect each selected
/// mechanism once, including sampled populations with no materialised
/// owners. A different draw cannot change the run's unit of time.
fn scenario_alignment(
    workspace: &Workspace,
    index: &Index,
    module: &str,
    definition: &deployment::Definition<'_>,
) -> Checked<Grid> {
    let name = deployment::reference(definition.reference);

    let result = workspace
        .economy(module, &name, &|| false)
        .unwrap()
        .ok_or_else(|| error(definition.reference, E::Unknown))?;

    let economy = result.as_ref().as_ref().map_err(Clone::clone)?;
    let mut grid = Grid::infer([]).unwrap();

    // Only the subsecond remainder affects an integral-Hz clock.
    // Check total tick range separately when installing each source.
    let mut include = |duration: millrace_model_ir::dynamics::Duration, site| -> Checked<()> {
        const SECOND: u128 = 1_000_000_000;

        let nanos = u128::from(duration.amount) * u128::from(duration.nanos);
        let fraction = Rational::new((nanos % SECOND) as i64, SECOND as i64).unwrap();

        grid = Grid::infer([grid.step(), fraction]).ok_or_else(|| super::Issue::new(site, E::Domain))?;

        Ok(())
    };

    for link in economy.links.values() {
        include(link.delay, link.site)?;
    }

    let fixed = economy
        .owners
        .values()
        .flat_map(|owner| owner.roles.values().map(|r| &r.mechanism));

    let sampled = economy.deferred.values().flat_map(|owner| owner.roles.values());
    let mut seen = BTreeSet::new();

    for id in fixed.chain(sampled) {
        if !seen.insert(id) {
            continue;
        }

        let node = index.node(id).ok_or_else(|| error(definition.reference, E::Unknown))?;

        for trigger in node.parts().filter(|n| n.kind() == Kind::Periodic) {
            let (period, after) = millrace_binder::routine::periodic(trigger)?;

            include(period, trigger.significant_span())?;
            include(after, trigger.significant_span())?;
        }
    }

    Ok(grid)
}
