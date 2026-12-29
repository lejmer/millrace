# Dates and civil periods

[Edition 1](README.md) · [Models and time](models.md) · [Library source](../../stdlib/std/time/calendar.mr)

## Civil dates

Use `std.time.calendar` for proleptic Gregorian dates in years 1 through 9999.
Both record construction and `date(year = y, month = m, day = d)` check
the month and its valid day range. A leap year is divisible by four, excluding
century years unless divisible by 400. A failed check rejects the date.
`ordinal` counts days from Monday 0001-01-01 at zero. `from_ordinal`
is its inverse on 0 through 3,652,058 inclusive. `weekday` uses that
same calendar throughout the supported interval.

`TimeOfDay` holds an hour in 0 through 23, a minute in 0 through 59
and an exact rational second in [0, 60). Use
`time(hour = h, minute = m, second = s)` to construct it. A `DateTime` combines a `date` field with a `time` field.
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

## Business dates

[std.time.business](../../stdlib/std/time/business.mr) uses an inclusive civil
coverage interval and a list of normal sessions. A session is an
opening-inclusive, closing-exclusive local interval. For an overnight
session the end is on the next date. Sessions for one opening date are
ordered and disjoint. A date is open when at least one session starts on
it. This definition concerns settlement days, not intraday execution.

Supply weekend weekdays and strictly increasing dated exceptions within
coverage. Each exception replaces the full session list, including on
weekends. An empty replacement closes that date. A calendar describes
one prepared information set. A caller constructing a calendar from an
announcement feed must first restrict that feed to the relevant observer
and vintage. A final list of actual closures is unsuitable for an earlier
participant decision.

`all_open` and `any_open` take a nonempty sequence of calendars. Require
coverage in every member, including when one answer would determine
the result. `is_open` queries a date. `next_open` and `previous_open`
search strictly past the supplied date. `add_business_days` counts only
open dates in the direction of the signed period, excluding its starting
date. A zero period preserves the starting date. Exceeding coverage or
the work limit is a failure.

`following` and `preceding` leave an open date unchanged and otherwise
search in the named direction. Their modified forms reverse direction
from the original date if the first candidate changes year or month.
`unadjusted` preserves the input. Supply a function with the same
signature for a custom rule.

## Coupon schedules

[std.finance.coupons](../../stdlib/std/finance/coupons.mr) supplies `schedule`. It requires
an increasing pair of dates and a positive month period. Traverse the
returned iterator in chronological order. Each boundary comes from its
contractual anchor. With `end_of_month` enabled, a month-end anchor
always rolls to month end. Otherwise clamp only when necessary.

A first stub anchors rolls at maturity. A last stub anchors them at
issuance. An exact division has no stub. A short stub preserves the
partial interval. A long stub combines it with one adjacent full period
when present. When no full period fits, keep a single interval.
The optional `stub` field identifies the requested rule on that interval.

Each coupon preserves both contractual dates and its regular reference
interval measured from the anchor. Apply `adjustment` to each accrual
boundary independently. Reject collapsed or reversed accrual dates.
Apply the payment adjustment to the original contractual end. Its calendar
and adjustment default to the accrual settings. Compute a fixing or
settlement from the appropriate field using its own business calendar.

## Accrual bases

[std.finance.accrual](../../stdlib/std/finance/accrual.mr) assigns each basis a distinct
unit in `FinancialTime`. `YearFraction<Y>` is exact. `AnnualRate<Y>`
and `VarianceRate<Y>` have inverse year units. `Volatility<Y>` has
inverse square-root year units. Convert a fraction explicitly with
`to_real` for real-valued arithmetic. The conversion retains its unit.
All five functions take named endpoints, as in
`act_360(start = issued, end = due)`.

When importing both `std.finance.accrual` and `std.evolution`, qualify
`Volatility` to identify its time basis.

```mr
module clocks;

using std.finance;
using std.finance.accrual;
using std.evolution;

unit Activity: Clock;

const annual: std.finance.accrual.Volatility<Act360> = 0.2;
const active: std.evolution.Volatility<Activity> = 0.2;
```

The first coefficient is per square root of an ACT/360 year. The second
is per square root of an operational second on the activity clock. Equal
numeric values do not make those units interchangeable. An unqualified
`Volatility` is ambiguous here.

| Function | Unit | Calculation on an increasing interval |
| --- | --- | --- |
| `act_360` | `Act360` | Elapsed calendar days divided by 360 |
| `act_365_fixed` | `Act365Fixed` | Elapsed calendar days divided by 365 |
| `act_act_isda` | `ActActISDA` | Split the half-open interval at January 1 and sum each share of its calendar year |
| `thirty_e_360` | `ThirtyE360` | Count 30 days per month and cap both day numbers at 30 |
| `thirty_360_us` | `Thirty360US` | Use the US end-of-month rule below |

For both 30/360 functions use 30 times the signed month distance plus
the adjusted end day minus the adjusted start day, divided by 360.
For the US rule, map a February month-end start to 30. When both dates
end February, also set the end day to 30. Cap the start day at 30.
Replace an end day of 31 by 30 if the adjusted start day is 30.
The European rule here has no February exception. Use zero for identical
dates and negate the forward fraction for reversed dates.

See the [OpenGamma Strata day-count conventions](https://strata.opengamma.io/day_counts/)
for the distinction between 30U/360 EOM, 30E/360 and 30E/360 ISDA.

## Civil time standards

Import `std.time` and `std.time.civil`. The abstract origin corresponds to
1970-01-01 00:00:00 TAI for physical interpretation. In a context
expecting `std.time.civil.Timestamp`, the binder accepts literal text or a
named constant and constructs the checked record. No text enters the
numerical engine. Only that canonical nominal type receives this
conversion. A timestamp uses a four-digit year, two-digit month, day,
hour, minute and second, with optional one to nine fractional digits.
A literal `T` separates date from time. No spaces or zone offsets are
accepted. Construct a `Timestamp` record directly for computed dates.

```millrace
const release = "2016-12-31T23:59:60Z";
const published: Instant = utc(release);
const next_day: Instant = tai("2017-01-01T00:00:37");
const gap: Duration = next_day - published;
```

`utc` requires the Z suffix and checks positive leap labels against
the pinned [IERS offset table through Bulletin C 72](https://hpiers.obspm.fr/iers/bul/bulc/Leap_Second.dat).
`tai` rejects Z and leap labels. The inverse operations `to_utc` and
`to_tai` return records. The UTC profile covers 1972-01-01 through
2026-12-31 inclusive. Reject dates outside this range instead of
extrapolating an offset. TAI uses the Gregorian library's range and
all conversions require exact representability in the rational domain.

`posix` maps seconds since the Unix epoch using uniform civil dates
of 86,400 seconds. `to_posix` rejects UTC leap labels since this
convention has no separate representation for them. The same UTC
coverage applies to both directions. No conversion consults the
machine clock, host time zone or network.

## Local schedules

Import `std.time.zones` alongside `std.time.calendar`, `std.time` and `std.time.civil`.
A zone carries its complete offset table and half-open POSIX coverage.
The spelling of a zone is a constant decoded by the module's `Names`
mapping. An unknown spelling fails at binding. No machine clock or
operating system settings participate.

```millrace
const stockholm: TimeZone = timezone("Europe/Stockholm");

const meeting: DateTime = DateTime
{
    date = date(year = 2026, month = 3, day = 29),
    time = time(hour = 2, minute = 30, second = 0),
};

const start: ZonedDateTime =
    resolve(
        meeting,
        zone = stockholm,
        missing = MissingTime.ShiftForward,
    );
```

The example resolves to 03:30 local time. At a gap, `ShiftForward` adds
the actual increase in offset to the requested local reading and
`ShiftBackward` subtracts it. During a fold, `AmbiguousTime.Earlier`
chooses the first physical occurrence and `Later` chooses the second.
Both policies default to rejection. The affected interval includes its
lower endpoint and excludes its upper endpoint. `local_time(start)`
returns the resolved label. `add_calendar_days(start, calendar_days(1))`
resolves the same wall time on the next date with explicit policies for
that date. The elapsed interval includes offset changes and leap seconds.

`UTC` and `fixed(utc_offset(total))` use the UTC conversion range. Offsets
are whole seconds east of UTC, strictly within one day. The bundled
`Europe/Stockholm` and `Europe/Berlin` table pins the
[IANA Europe rules](https://data.iana.org/time-zones/tzdb/europe)
for UTC years 1996 through 2026. A custom `TimeZone` supplies
`first`, `end`, `initial` and increasing `OffsetChange` records with
POSIX `epoch` seconds and `after_offset`. Changes must be strictly
internal, change the offset and have disjoint local anomaly intervals.
Out-of-range instants fail. Local clock labels cannot represent leap
seconds. Use `to_utc` directly for those instants.
