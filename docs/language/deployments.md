# Simulation experiments

[Edition 1](README.md) · [Models and time](models.md) · [Complete example](../../examples/sundvik/experiments.mr)

## D1. Selection and binding

An annual simulation experiment is an `expt` with a `bind calendar` or
a named measurement. It contains exactly one `using` of a visible economy
scenario, exactly one calendar, other service and clock bindings as
needed and zero or more measurements. A policy experiment contains one
`using` of a visible annual experiment and at least one scalar intervention
or model substitution.
The selected baseline must declare measurements to identify the two arms.
Neither form accepts other members or contracts. These forms are distinct
from [periodic experiments](models.md#m12-periodic-recording) and
[port interventions](studies.md).

The [Sundvik scenario](../../examples/sundvik/sundvik.mr) exports the actor
graph. Its experiments import the graph and select a calendar and services.
The complete example also binds the accounts, clocks and command links.

```millrace
module experiments;

using std.finance;
using contracts;
using sundvik;

expt Annual
{
    using Sundvik;

    bind calendar =
        Calendar(
            year = 2025,
            currency = SEK,
            granularity = 1 microsecond,
            period = 24 hours,
            seed = 17,
            closed = [Holiday(month = 1, day = 1)],
        );

    bind northLine =
        CreditLine(
            lender = coastBank.cash,
            borrower = north.cash,
            ceiling = 30_000_000,
        );

    record outstanding = Principal(northLine);
}

expt PayrollBridge
{
    using Annual;

    intervene northLine.ceiling = 65_000_000;
}
```

Member order is immaterial. Binding paths, measurement names and change
paths must each be unique within their own set. Forward references to
services are valid. Resolve unit paths in the baseline module and owner,
resource, link and handler paths in the selected scenario. Reject missing,
ambiguous and incompatible targets before executing either arm.

The constructors below are case-sensitive contextual forms. Fields are
named unless explicitly positional. Reject unknown, duplicate or omitted
required fields. Arguments are paths, literals, duration expressions or
the listed nested forms. General expressions and user calls are invalid
here. Numeric arguments are nonnegative literals. Counts and identifiers
require integers. Currency amounts use integer or decimal **major** units
of the calendar currency. Convert exactly once to signed 64-bit minor
units. Reject overflow or fractional minor units without rounding.

## D2. Calendar and schedules

`Calendar` requires `year` (1 through 9999), `currency` (a unit of
`std.finance.Currency`) and `period` (a positive duration dividing the
year exactly). An optional `granularity` is a positive duration whose
reciprocal in seconds is an exact positive integer `hz`. Every tick
of the selected calendar must fit the nonnegative integer timeline.
By default use the greatest common divisor of one second, the calendar
period, declared service delays, workshop periods and schedule intervals.
Additional mechanism requirements must align or preparation fails.
Optional `seed`
defaults to zero. Group and replicate start at zero. An external seed or
replicate selection applies to the whole run, including both arms of a pair.

Tick zero is January 1 at 00:00 UTC in the proleptic Gregorian calendar.
Each day has 86,400 seconds. The year ends just before tick
`days * 86400 * hz`. A trading day is a Monday through Friday outside
`closed`, an optional list of distinct valid `Holiday(month = m, day = d)`
values in that year. Its default is empty.

Duration fields take closed expressions of type `std.time.Duration`.
Evaluate them once during preparation, including named constants and
rational subdivisions. Require an exact nonnegative number of ticks up
to and including 2^63 − 1. A granularity of `1 second / 3_000_000_000`
can represent both 1 nanosecond and 1/60 second. A clock literal
`HH:MM` as a primary expression is valid only in the clock fields below.
It denotes UTC hours and minutes on the selected date.

Bind a `Replay()` occurrence path to one of these schedules.

- `Monthly(day = d, time = t)` fires once at t on day d of every month,
  including weekends and holidays. Reject d if any month lacks that day.
- `TradingDays(time = t)` fires once at t on each trading day. Supplying
  both `interval` and `until` repeats from t by the positive interval
  strictly before the later end clock. Restart the sequence each day.

Expand to ordered absolute ticks before execution. Compute the required
capacity from the supplied schedules and check it before expansion.
Report overflow or reservation failure without truncating the schedule.

## D3. Authority and services

Bind each account resource to a `Grant` with a unique `serial` and exactly
one of `opening` (exact amount) or `maximum` (per-member bound for a
population). The grant covers the full calendar year in its currency,
using `std.finance.Account` version 1, scope 1. The account declaration
still determines actual opening cash.

| Binding | Required fields | Optional fields |
| --- | --- | --- |
| Instrument unit = `Asset` | `issuer` owner, `mark` price | None |
| Custody name = `Position` | `account`, `asset`, `opening` whole units | `book` for market access |
| Book name = `OrderBook` | `operator` account, `asset`, `open` and `close` clocks, `settlement` duration, `lottery` integer | `tape` handler and `latency` duration together |
| Desk name = `CreditLine` | `lender` and `borrower` accounts, `ceiling` amount | `capacity` count, default 1 |
| Shop name = `Workshop` | `position` custody name, `worker` account, `wage` amount, `product` whole units, `price` per unit, `period` duration | None |

An asset resolves to one unit of `std.finance.Instrument`. Reject repeated
installation through different spellings. Each book opens on trading
days from `open` inclusive to `close` exclusive, with `open < close`.

Bind each live command link to one operation. Credit operations
`Borrow`, `RepayAvailable`, `Refinance`, `Default`, `Recover` and
`WriteOff` take a positional desk name. `Hire` and `Purchase` take a shop.
`ReplacePair` and `Ioc` take a mandate account. Each accepts optional
`rank` defaulting to zero. `Handler()` selects only the receiving
handler. Apply the same [service eligibility and ownership checks](../design/economies/selection.md)
and [commit rules](models.md#m11-institutional-commands) as for imported
selections. A valid command may still be refused at commit.

## D4. Measurements

`record name = Metric(target);` selects one scalar for each complete
calendar period. The target is positional. Account, position and tape
readings select singleton slots. Route flows include all sender lanes.
Measurements grant no additional reads to actors.

| Metric | Target | Period value |
| --- | --- | --- |
| `Balance`, `Position`, `Principal` | Account, custody name, desk respectively | Closing cash, title or principal |
| `Paid` | Account | Accepted outgoing ordinary payments |
| `Traffic` | Link or handler | Delivered envelopes |
| `Accepted`, `Rejected` | Command link | Count of decisions of that kind |
| `Quantity`, `Amount` | Compatible command link | Sum of accepted receipt quantities or amounts |
| `Traded` | Book | Shares matched, once per fill |
| `LastPrice` | Tape handler | Last price delivered in the period, missing without a print |

A partial period remains open. A paired comparison requires measurements
and an inclusive horizon ending a complete period. Sum flows across
periods and use the final period for stocks and last prices. Exclude a
pair from a measure if either observation is missing.

## D5. Policy arms

`intervene binding.field = literal;` replaces an existing service term
using the baseline's units and constraints. The permitted fields are
`Asset.mark`, `Position.opening`, `CreditLine.ceiling`, `CreditLine.capacity`,
`Workshop.wage`, `Workshop.product` and `Workshop.price`. Use the binding's
declared path on the left. Apply all changes together and validate the
result before starting. Policy chains are invalid.

A policy may also replace a model at one specific instance path.

```millrace
expt RentBuffer
{
    using Annual;

    substitute operators.home.consumption = PrecautionaryConsumption;
}
```

The path begins with the scenario owner or population and the installed
role, followed by one or more nested instance names. Resolve the replacement
in the baseline experiment's module. A path must select exactly one use in
that role template. Apply it to every lane of that template. Reject unknown
paths, duplicate replacements and recursive expansion. Require identical
names, port kinds and resolved types for inputs, parameters, observations
and outputs. Recheck the original arguments against the selected defaults,
the lifetime restrictions and all selected contracts. A replacement has
no additional observation permissions. A substitution changes no sibling
role using the same model or mechanism. Preserve the selected definition
identity in the job and report the two qualified names in the comparison.

Each arm starts from its own initial state. Hold the scenario, calendar,
random coordinates and measurements fixed across each pair. The experiment
names identify the arms. Report effects as policy minus baseline.
