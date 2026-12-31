# M10.6a · Time, calendars and clocks

[Decision record](empirical-language.md) · [Data and information](empirical-queries.md) ·
[Existing execution semantics](execution.md) · [Processes](dynamics.md#processes-and-stochastic-contract)

**Design record.** See the [calendar reference](../language/calendar.md)
and [operational clocks](dynamics.md#operational-clocks) for supported
ranges, policies and interfaces. The engine retains one canonical timeline for
causality, settlement, information availability, event ordering and replay.
Individual observations and processes can operate on other coordinates.

## Uniform time and physical interpretation

Use ordinary declarations in `std.time` with stable identities recognised
by the compiler. User declarations with the same spelling have no special
authority. The language owns duration literals and the general
[affine operations](empirical-language.md#spaces-and-points).

```millrace
dim Time;
unit Second: Time;

qty Duration = rational[Second];
point Instant: Duration;

const start: Instant = origin;
const interval = 1 second / 60;
const first = start + interval;
const second = start + 2 * interval;
```

An instant belongs to a universal abstract uniform timeline. Experiments
can use that timeline without a civil date. For physical use, anchor
`origin<Instant>` at 1970-01-01 00:00:00 TAI. Map UTC, POSIX and other
external time standards explicitly through library conversions. Record
the source standard, conversion rules, leap-second tables and time-zone
data with the snapshot. Reject conversions with insufficient information
under the selected policy. Host locale, clock or zone cannot affect replay.

```millrace
const opening = utc("2026-01-05T08:00:00Z");
const reference = tai("2026-01-05T08:00:00");
const closing = opening + 8 hours;
```

Use explicit standard-library helpers such as `utc` and `tai`. They
interpret different standards. No generic `instant(...)` constructor
was adopted. Check constants at compile time when the required rules
are pinned and available. Validate supplied data before use.

## Exact coordinates and execution ticks

Separate the value an expression denotes, the encoding of an absolute
timestamp and the integer coordinate used for scheduling.

1. Preserve exact signed rational durations subject to checked range
   limits. An absolute rational point can use signed whole seconds and
   a reduced nonnegative fraction strictly less than one. Use a positive
   denominator and canonical zero `0/1`. For example, −0.25 seconds is
   −1 whole second plus 3/4. This avoids multiplying a large epoch offset
   by every subsecond denominator. The difference of two representable
   points can overflow the displacement type. Check the reduced result.
2. Keep timestamp columns in a lossless native encoding where possible,
   or share a column origin and scale across integer offsets. Materialise
   a general coordinate only as needed. The split design with three
   64-bit fields costs 24 bytes per value against 8 for a relative tick,
   before metadata. Benchmark both and avoid per-row allocations.
3. Subtract the experiment origin and divide by a shared rational tick
   duration during preparation or checked conversion. Require an exact
   integer in the supported range for scheduled instants. Preserve the
   current [tick and batch checks](../../crates/millrace-symbols/src/dynamics.rs),
   including the current positive tick ceiling of `2^63 − 1`. A batch orders
   work at one instant and consumes no elapsed time. Keep rational
   arithmetic out of ordinary queue operations.

Choose the coarsest sufficient exact grid automatically. Permit an explicit
positive `granularity` in an experiment. Reserve `res` for resources.

```millrace
bind calendar =
    Calendar(
        year = 2025,
        currency = SEK,
        granularity = 1 nanosecond,
        period = 24 hours,
        seed = 17,
        closed = [],
    );
```

Include the horizon, scheduled offsets relative to the execution origin,
recurrences, delays, relevant imported timestamp grids and offsets,
mechanism requirements and solver constraints. For rational requirements
compute their common divisor using checked arithmetic. Preserve the grid
and origin for replay. Select from declared requirements without making
future data observable through inferred granularity. Validate runtime
values that could not be proved representable earlier.

For 1 ns and 1/60 s the coarsest common tick is 1/3,000,000,000 s.
One nanosecond takes 3 ticks, one frame 50,000,000 and 365 elapsed days
94,608,000,000,000,000. An explicit grid of 1 ns cannot represent that
frame. Diagnose the conflicting requirement. Include offset alignment,
overflow and negative absolute times in tests. A finer grid can exceed
the horizon limit even when each period fits.

An unconstrained clock uses one second. A written deployment includes
whole seconds, each selected role's periodic interval and initial delay,
scenario link delays and the bound service and schedule periods. Infer
before population expansion. A source may also pin its own frequency.
An explicit step has priority and must represent every required offset.
The reciprocal of a Calendar step must be a positive integer in the
rational denominator domain. The full calendar must fit the timeline. Store reduced rational terms in signed 64-bit components.
Use checked wider intermediates for absolute timestamp conversion.
The scheduler accepts exact integer offsets from zero through 2^63 − 1 ticks
inclusive. Validate a dynamically supplied offset before admission. Fail
on overflow, a fractional tick or an invalid order. Never silently round
or use future rows to choose the grid.

## Deliberate discretisation

A continuous draw need not lie on any selected grid. Require the researcher
to choose how to discretise, or reject an off-grid scheduling request.
Use `floor`, `ceil` and `round`. Preserve single-argument `floor` and use
a compatible positive step for grid operations. For affine points the
default anchor is the point origin. Allow an explicit compatible anchor.

```millrace
let rounded_delay = ceil(waiting_time, 1 nanosecond);
let price = round(theoretical_price, tick_size);
let next_bar = ceil(timestamp, 5 minutes, market_open);
```

Round towards negative infinity, positive infinity or nearest with ties
to even respectively, measured in grid steps from the anchor. Test
negative inputs, a tie and a positive delay rounded to zero. A distribution
or arrival helper may take an explicit equivalent policy. Record the
policy with the results. Keep mathematical process approximation separate
from engine tick representability.

## Civil dates and intervals

Keep civil types and operations in the standard library. The following
names express the intended separation of responsibilities.

| Type | Meaning |
| --- | --- |
| `Date`, `TimeOfDay` | Valid civil calendar date and local clock reading respectively |
| `DateTime` | Civil date and time without a zone |
| `TimeZone`, `UtcOffset` | A named rule set and a fixed offset respectively |
| `ZonedDateTime` | An unambiguous instant paired with its zone |
| `Months`, `Years`, `CalendarDays`, `BusinessDays` | Signed counts interpreted by calendar operations |

Use record construction such as `Months { count = 3 }` and convenience
functions such as `months(3)`. Civil periods are context dependent.
Reject adding a month as an affine displacement.

```millrace
const stockholm = timezone("Europe/Stockholm");

const local_opening = DateTime
{
    date = date(year = 2026, month = 1, day = 5),
    time = time(hour = 9, minute = 0, second = 0),
};

const opening = resolve(
    local_opening,
    zone = stockholm,
    ambiguous = AmbiguousTime.Earlier,
    missing = MissingTime.ShiftForward,
);
```

Default to rejection for an ambiguous or missing local time. Offer
`Earlier` and `Later` for a fold, `ShiftForward` and `ShiftBackward` for
a gap. Specify the exact shift and scheduling skip policies when integrating
the [existing civil triggers](../language/models.md#elapsed-and-civil-triggers).
Test both transitions, pin the zone rules and diagnose invalid constants
at compile time when possible.

`1 day` and `24 hours` both mean 86,400 elapsed seconds. Advancing a
zoned time by `calendar_days(1)` preserves its local time subject to
resolution policy. Across a one-hour transition this may take 23 or
25 elapsed hours. Advancing by `business_days(2)` requires a calendar.

For 31 January 2025 plus one month, `MonthOverflow.Reject` fails,
`Clamp` yields 28 February and `Carry` yields 3 March. Reject by default.
Month advancement need not be associative. End-of-month preservation
belongs to the schedule rule.

## Business calendars and schedules

Compose recurring weekend and session rules with typed, mapped data
for holidays, exceptional openings, closures and shortened sessions.
Keep the actual closure and each participant's knowledge of it distinct.
An unexpected holiday announcement must respect the same information
boundary as a revised quote.

```millrace
let exchange =
    business_calendar(
        first = coverage_start,
        last = coverage_end,
        weekends = [
            Weekday.Saturday,
            Weekday.Sunday,
        ],
        normal = regular_sessions,
        exceptions = holidays,
    );

let settlement_calendar =
    all_open(
        [
            exchange,
            london_exchange,
        ],
    );

let settlement =
    add_business_days(
        trade_date,
        business_days(2),
        calendar = settlement_calendar,
    );
```

`all_open` requires every calendar, `any_open` at least one. Provide
`is_open`, `previous_open` and `next_open`. Bound searches by known
coverage. Preparation can build compact bitsets and session indexes
where the coverage, vintage and visibility scope permit reuse.

Use ordinary functions for extensible conventions, including following,
modified following, preceding, modified preceding and unadjusted dates.
For modified following, crossing a month boundary switches to the preceding
open date. Check both month and year. Keep genuinely closed policy choices
as enums. Allow user functions with the same signature.

```millrace
let coupons =
    schedule(
        start = issuance,
        end = maturity,
        period = months(3),
        calendar = settlement_calendar,
        adjustment = modified_following,
        end_of_month = true,
        stub = Stub.ShortFirst,
    );
```

Generate contractual boundaries from the anchor. A January 31 monthly
end-of-month schedule must return to March 31 after February 28.
Feeding a clamped or adjusted date into the next period causes drift.
Keep contractual start and end, accrual start and end, payment date,
reference coupon period and irregular first or last period classification
separate. Allow distinct fixing, payment and settlement calendars.

## Financial time

Distinguish financial accrual from physical elapsed time and distinguish
day-count bases in the type system. Use separate units of a financial
dimension. Library names below illustrate the design.

```millrace
dim FinancialTime;

unit Act360: FinancialTime;
unit Act365Fixed: FinancialTime;
unit ActActISDA: FinancialTime;
unit Thirty360US: FinancialTime;
unit ThirtyE360: FinancialTime;

qty YearFraction<Y: FinancialTime> = rational[Y];
qty AnnualRate<Y: FinancialTime> = real[1 / Y];
qty Volatility<Y: FinancialTime> = real[1 / Y ^ (1 / 2)];
qty VarianceRate<Y: FinancialTime> = real[1 / Y];
```

Day-count functions can receive accrual dates, reference coupon dates,
frequency and calendars where required. Keep exact fractions until an
explicit numerical conversion. Multiplying a rate by accrual of the same
basis cancels its time unit. Reject seconds, an untyped return or a
different basis in its place. Trading-session annualisation is a separate
convention. Never assume a fixed conversion between arbitrary bases.

For a diffusion over `Y`, drift per `Y` times an increment of `Y` is
dimensionless. Volatility per square root of `Y` times a Brownian increment
of square root of `Y` is also dimensionless. Both stock-price terms then
have price units. Check mismatched annualisation at the boundary. This
example places no Brownian requirement on other processes.

## Observation and evolution clocks

Keep three capabilities separate.

1. **Coordinate transformation.** A pure function maps a coordinate to
   another quantity or point. A conversion supplies no scheduling authority.
2. **Observation.** A pure transition consumes the previous state and
   a visible input, producing new state and zero, one or many observations.
   Use an incremental library `scan`. Preserve event time, effective
   availability, causal source and emission ordinal. Support volume bars,
   filters and Renko observations of simulated as well as empirical prices.
3. **Evolution.** A model supplies a time coordinate to a process. Its use
   creates obligations on the clock, the process and the numerical method.
   Require adapted, nondecreasing evolution where time change demands it.
   Permit plateaux and jumps. Do not require continuity, absolute continuity
   or Itô dynamics. Preserve the canonical delivery and settlement timeline.

For example, distinguish separate activity clocks with ordinary unit
parameters. The rate converts an elapsed physical duration into a
displacement on one operational clock.

```millrace
dim Clock;
unit PositiveActivity: Clock;
unit NegativeActivity: Clock;
unit OperationalSecond<C: Clock>: Time;

qty Elapsed<C: Clock> = rational[OperationalSecond<C>];
qty ActivityRate<C: Clock> = real[OperationalSecond<C> / Second];

point ActivityInstant<C: Clock>: Elapsed<C>;
```

An increment of `Elapsed<PositiveActivity>` cannot advance an
`ActivityInstant<NegativeActivity>`. A real-valued rate integral also
requires an explicit numerical policy before entering an exact coordinate.

Illustrative observation transition for a threshold crossing, with at most
one emission per input. A Renko implementation must also handle a move
crossing several levels.

```millrace
func movement(
    previous: MovementState,
    price: Price<SEK, North>,
    threshold: Price<SEK, North>,
) -> Transition<MovementState, Price<SEK, North>>
    requires(threshold > 0)
{
    let change = price - previous.reference;

    if abs(change) < threshold
    {
        return Transition
        {
            state = previous,
            emitted = [],
        };
    }

    return Transition
    {
        state = MovementState
        {
            reference = price,
        },
        emitted = [price],
    };
}
```

Specialise transitions and bound buffers without allocating a collection
on every event. Checkpoint state, pending emissions and stable order.

The [operational clock contract](dynamics.md#operational-clocks) specifies
the scenario binding, solver obligations, refinement, jumps, feedback
ordering and driver dependence. Test an activity-driven stochastic
volatility process observed through Renko. Include a Janiform-style case
with separate positive and negative operational clocks driving Lévy
components, event feedback and possible subordinators. Independent
coordinates must remain distinguishable through parameterised units and
points. Do not infer independence from separate clock identities.
