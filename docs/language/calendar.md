# Dates and civil periods

[Edition 1](README.md) · [Models and time](models.md) · [Library source](../../stdlib/std/calendar.mr)

## Civil dates

Use `std.calendar` for proleptic Gregorian dates in years 1 through 9999.
Both record construction and `date(year, month, day)` check the month
and its valid day range. A leap year is divisible by four, excluding
century years unless divisible by 400. A failed check rejects the date.
`ordinal` counts days from Monday 0001-01-01 at zero. `from_ordinal`
is its inverse on 0 through 3,652,058 inclusive. `weekday` uses that
same calendar throughout the supported interval.

`TimeOfDay` holds an hour in 0 through 23, a minute in 0 through 59
and an exact rational second in [0, 60). `time(hour, minute, second)`
constructs it. A `DateTime` combines a `date` field with a `time` field.
It carries no offset, leap-second convention or time zone. It cannot
determine a physical instant on its own.

## Period arithmetic

Each of `CalendarDays`, `Months`, `Years` and `BusinessDays` wraps a signed
integer count. Construct them with `calendar_days`, `months`, `years`
and `business_days` respectively. These types do not displace an
`Instant`. An elapsed `1 day` is exactly `86400 seconds`.

`add_days` shifts a date by the given count of calendar days.
`add_months` shifts the month index once and preserves the day when
possible. `add_years` shifts by twelve months per year. Reject a result
outside the supported years. For a day absent from the target month
the optional named argument `overflow` chooses the rule.

| MonthOverflow member | Rule | 31 January 2025 plus one month |
| --- | --- | --- |
| Reject (default) | Fail the operation | Invalid date |
| Clamp | Use the last day of the target month | 28 February |
| Carry | Add the excess days to that last day | 3 March |

Always compute a recurring schedule's unadjusted dates from its original
anchor. Clamping twice by one month from 31 January 2025 yields 28 March.
A single two-month shift from the original anchor yields 31 March.
