# Empirical inputs

## E1 Schemas and mappings

A `dataset` declares a nominal schema with a record payload. Resolve
generic arguments in the caller, then substitute them into the role and
payload types in their defining modules. Each schema declares exactly one
`time` and one `available` field of type `std.time.Instant`. The first
identifies economic time. The second determines when the version becomes
visible to a reader with immediate delivery. A single-series feed may
also declare one integer `key` (sequence within an economic instant) and
one integer `revision`. Each defaults to zero when omitted. Field names
must be unique across the role and payload lists.

A `mapping` belongs to one concrete schema specialisation. An experiment
or scenario can select it with `via`, supply an inline mapping or use the
default mapping. Unspecified fields retain their logical names. A physical
column name or path must be a nonempty string literal or a named
[text constant](source.md#l6-compile-time-text) without NUL. Reject
duplicate logical or physical names. Resolve named strings in the module
containing the reference. See the [schema example](examples/history.mr).

`data` binds a logical name to a provider. The written file adapters
are `Parquet` and `Csv`. The compiler, editor and language server can
check the shape of the binding without reading the data. The study host
resolves the location relative to the entry file directory and rejects
absolute paths and escapes. One source declaration has one immutable
snapshot per preparation. CSV uses UTF-8, comma separators, double quotes
and decimal points. Quote the entire field and double embedded quotes.
Only a delimiter or the end of the record may follow a closing quote.
A quoted field can span lines. Check quoting even for ignored columns.
The reader limits a logical record to 8 MiB and 65,536 columns. When
reporting malformed quoting (`MR-D004`), count records from the header
and columns in physical order, both from zero. For an invalid value
(`MR-D005`) count data rows from zero, excluding the CSV header. Keep
the original data row index through Parquet pruning and event filtering.
Identify the field in the source without printing the offending value.

Plain integer timestamps in either format denote nonnegative ticks from
the canonical origin. The default step is one second. A provider accepts
a named, constant Duration after its location, for example
`Csv("ticks.csv", granularity = 1 nanosecond)`. It must have a positive
integral number of ticks per second fitting u32. Sample boundaries and
knowledge cutoffs must fall exactly on this grid within 2^62 ticks.
Compare across sources in exact seconds. Include the frequency in the
snapshot digest and report it alongside native tick counts. The CLI
`--as-of` option takes ticks of the selected training source.
Integer sequence and revision fields must be nonnegative and fit the
reader's u64 and u32 respectively. The file readers first admit integer
fields through a signed 64-bit coefficient. Parquet `UINT_64` annotations
on integer keys, event ticks, delivery ticks and revision counters
are accepted within that range. Check for the high bit before using
a selected value. Unsigned annotations on numeric payloads require
explicit conversion outside this profile.

The static study profile reads required booleans, integers and exact
fixed decimals. A rational quantity uses the number of decimal places
declared by its unit, from 0 through 18. The adapter converts display
units into storage units once. For example, 104.50 SEK with two decimal
places corresponds to 10450 storage units. Reject inexact conversion,
missing fields, null required values, unordered facts and duplicate keys
with the same revision. The raw in-memory snapshot API expects values
in storage units.

### Enum encodings

A mapping whose target is an enum assigns each member exactly one
distinct external value. Use either nonempty constant strings or signed
64-bit integer literals throughout a mapping. A dataset column can
select that encoding with `side: "direction" via Letters;`. The encoding
must name the same enum identity as the field. Omission, duplicate
codes, incomplete coverage and a mixed domain are binding errors.
See [two physical feeds for one enum](examples/sides.mr).

Decode Parquet UTF-8 byte arrays or integer columns and corresponding
CSV fields during preparation. A nullable field can contain a missing
value. An unknown code is always an error, even with a member called
`Unknown`. Fingerprint the entire encoding, including unused codes.
Use one u32 per row and a shared dictionary for names. The Rust snapshot
API exposes decoded enum observations through `variant`. The required
scalar study binding below accepts numerical and Boolean fields.

## E2 Required scalar observations

The [payoff experiment](../../examples/empirical/payoff.mr) uses a
single-series as-of query at two closed, exactly representable instants.

```millrace
bind option.spot = quotes.known_at(first_release).asof(expiry).required().price;
```

The observation port constrains the result of the entire binding
expression. Pass a view narrowed by a closed `known_at` argument to
an ordinary selector function, or use the direct form above. A binding
uses one source or sample partition with one initial knowledge limit.
It may make multiple selections within that limit. The compiled procedure
checks the row and field contracts before exposing each selected payload.
The JSON `reading.observations` array records every successful selection
in evaluation order. An empty array records that no payload was selected.
For the direct form, evaluate the instant arguments as follows. The first is a knowledge
cutoff. The second is inclusive economic time. Select the greatest
eligible economic key and its latest visible revision. A required lookup
with no eligible fact fails before any case executes. The CLI's JSON
input metadata includes the selected key, revision, availability and
snapshot fingerprint. Reopening a changed file rebuilds the snapshot.
A snapshot fingerprint covers the complete input, including later rows.
Keep it separate from model-visible values.

This static profile supports immediate delivery and exact grid
timestamps. The in-memory view API also supports delayed delivery, batches
and explicitly restricted windows. [Library selectors](#e7-selecting-a-derived-observation)
support optional results. A scalar study binding must resolve to a
present value. Use the [publication adapter](#publication-streams-in-dynamic-runs)
to deliver successive observations to a running scenario.

## E3 Research samples

A scenario or experiment may declare `sample forecast` with uniquely
named partitions. A partition selects a half-open economic window with
named `start` and `end` instants. Require a strictly positive span.
Use `training`, `validation` and `holdout` for the intended purpose.
Names are unique within a group and roles may repeat. For the static
window profile, reserve the entire declared target interval. Within one
procedure reject overlapping windows of distinct purposes on the same
specialised logical schema even across providers. Same-role windows can
overlap unless an explicit postcondition forbids it.

Write `ensures(disjoint(history, recent))` on a sample to assert disjoint
windows. Partition names are in scope in postconditions. A precondition
cannot depend on membership. Conditions and guards in the static profile
can use closed Boolean expressions. Type-check a guarded obligation even
when the guard is false. Only evaluate the obligation on the selected
path. The compiler checks the declared boundaries without loading rows.

In E2 a qualified partition such as `forecast.history` can replace the
source name. Apply both of its bounds before testing delivery. Retain the
name, role and bounds in the JSON evidence. A row outside the partition
cannot satisfy a required lookup. These checks cover direct economic
windows. They do not prove independence, absence of preprocessing leakage
or disjoint label horizons.

## E4 Study information clauses

Write information predicates in study preconditions and postconditions.
Use an output only in a postcondition. A negated predicate requires the
corresponding negative fact. Unresolved evidence cannot establish it.

- `depends_on(value, source)` checks for a contribution from a named input
  port, source or sample partition, including control dependencies.
- `depends_only_on(value, a, b)` checks the origin of each contributing
  empirical or varying input against a nonempty allowlist. Fixed literals
  add no empirical origin. A port can still be named explicitly in a
  direct dependency check.
- `available_at(value, t)` bounds the knowledge used in selecting each
  observation. The cutoff matters even when an older price was selected.
  The absence of a later published revision can itself convey information.
- `known_by(value, observer, t)` also requires the declared study instance
  as observer. This clause does not grant access to data.

Check scalar expression dependencies through the selected arm of a
conditional. Always include the condition. Resolve fixed guards first.
A guarded clause may use the facts established by its own guard.
Study postconditions may also use passed preconditions and `given`
filters. A conditional precondition counts only when the guard matches
or is proved active. Never rely on a sibling postcondition, unused
candidate or an overridden model default. For unresolved choices,
a source absent from both arms and the guard cannot influence the result.
Retain pending checks when the choice depends on the run's values.
Check each surviving case before producing results. A mandatory static
clause needs proof during compilation. Reject unsupported proofs,
including unresolved conditions at execution.

### Information clauses in procedures and definitions

Within a function or method a source names a formal input. Within a
model, actor or mechanism it names an input port. A source reference
in the allowlist does not read the port. Output and definition clauses
can follow other definitions back to their original inputs.

```millrace
func forecast_value(
    use_recent: bool,
    history: real,
    recent: real,
    unseen: real,
) -> real
    ensures(depends_only_on(result, use_recent, history, recent))
    ensures(!depends_on(result, unseen))
    = if use_recent then recent else history;
```

Changing the condition to `unseen > 0.0` violates both clauses on every
path. Changing only the true arm to `unseen` makes the violation depend
on `use_recent`. Retain a check for that arm unless the active guard
or a checked requirement already decides it. A helper returning only
its first argument contributes no dependency from its unused second
argument. A record field selection follows that field and the choice of
record. A literal contributes no sources.

The procedure checker accepts a whole `depends_on` or `depends_only_on`
condition with optional negation. It specializes a bounded analysis at
each clause, following direct calls, immutable definitions, Boolean
requirements, branches and early exits. Data never needs an extra
runtime provenance field. Failed proofs under `static requires`,
opaque calls, loops in the proof and paths that cannot be distinguished
safely are rejected. The current bounds are 256 alternatives per step,
32 nested calls and control scopes, and a shared million-unit proof
budget for a routine group. These are compiler limits.

Availability and observer checks currently use the study boundary.
The study checker accepts ports and the scalar expression graph with
Boolean and elementary comparison guards. Arbitrary observer policies
and information flow through separately estimated parameters need
additional evidence.

## E5 Historical estimators

The Rust host exposes a named training partition through
`millrace_host::empirical::Training::open`. Supply the checked study,
sample and partition names, project root, knowledge time and cancellation
token. The written profile uses an explicit grid, a single series and immediate
delivery at publication. The underlying `millrace::estimation::Sample`
accepts an explicit observer, policy identity, entity and tick duration.

Project numeric columns with `series`. Reuse the pinned input for refits.
The projection excludes later economic events as well as late revisions.
A missing value, repeated eligible timestamp, invalid domain or exhausted
row budget fails the projection. Validation and holdout roles cannot train.
Each successful result identifies its input, method version and work count.

| Method | Interpretation | Uncertainty |
| --- | --- | --- |
| `mean` | Arithmetic mean in storage units | Standard error for independent observations |
| `regress` | Paired least squares with intercept and bounded slope, identical snapshot, policy, window and event times | Slope standard error for an interior solution with independent homoscedastic residuals and positive residual degrees of freedom |
| `log_returns` | Independent Gaussian log increments over actual elapsed seconds | Inverse expected information for log drift then volatility, with zero off-diagonal |

For prices `P`, define each return by `log(P[i] / P[i-1])`. Fit the
historical log drift from the total return divided by elapsed seconds.
The variance rate is the mean squared residual after dividing each
residual by the square root of its own interval. At least two increments,
positive prices and a resolvable positive variance are required.
`LogFit::innovation` returns the standardised residual of a given pair.
The reported variances are asymptotic and conditional on this law.
They omit dependence, observation noise and input uncertainty.

Supply prices already adjusted according to a documented split and
dividend convention using information available at the cutoff. The host
makes no corporate action adjustments. Units are per second for log drift
and per square root second for volatility. These estimates do not select
a pricing law, a numeraire or a risk premium. A failed fit has no usable
parameter result. Custom Rust objectives can iterate the exact points.

## E6 View parameters

A dataset declaration names an observation schema. It does not construct
a runtime value. A `view Quotes` parameter requires that named schema
and its exact type arguments. A `view dataset<Quote>` parameter accepts
any authorized view with that exact payload. Neither accepts a sequence.
The structural conversion can erase a schema constraint but cannot
assert one. A `D: dataset<T>` argument denotes a schema whose payload
is `T`. Use `view D` for its values. Repeated occurrences of `D` must
identify the same schema with the same substitutions.

```millrace
func recent<T, D: dataset<T>>(
    pos source: view D,
    start: Instant,
    end: Instant,
) -> view D
    = source.window(start = start, end = end);
```

A view retains its original source handle, observer constraints and
knowledge boundary through function calls and conversions. A structural
conversion does not copy rows or replace the underlying schema.
`known_at(cutoff)` narrows knowledge to the earlier boundary.
`window(start = a, end = b)` intersects economic time with the half-open
interval [a, b). Equal endpoints and disjoint windows give an empty view.
Reversed endpoints fail. Both operations preserve the concrete schema.
They neither open files nor materialize a table. Only preparation supplies
a source handle. Views cannot be reconstructed from exported display data.

## E7 Selecting a derived observation

`std.observations` supplies generic `latest`, `asof` and `between`.
The primitive `last()` selects the greatest eligible key in the window.
`asof(t)` additionally limits event time to at most `t`. Both return
`T?` and select the latest eligible revision at the chosen key.
`required()` on a nullable value is a checked assertion of presence.

```millrace
func midpoint(pos item: Quote) -> rational
    = (item.bid + item.ask) / 2;

func prices(pos quotes: view Quotes) -> view dataset<rational>
    = quotes.map(midpoint);

func price_at(pos quotes: view Quotes, cutoff: Instant) -> rational?
    = prices(quotes).asof(cutoff);
```

A projection takes a single positional payload. Its result has a new
structural schema. The original source, availability, order and window
are preserved. A projection cannot return a view, function or nullable
payload. The latter would make an absent observation indistinguishable
from a null projection.

The procedure VM requires a prepared reader for selection. It chooses
one vintage before running the row and field contracts and then the
projection chain. No eligible observation means no callbacks. A contract
failure on the chosen vintage fails evaluation. It never falls back to
an earlier row. The reader counts inspected candidates against the work
budget. Both delayed delivery and publication restrict visibility.

## E8 Ordered observations

`std.observations.observations(source)` returns a lazy iterator of
`Observation<T>` values. Each item has a `value` of the view payload
type and a `stamp` with `event_time`, `delivery_time`, `sequence` and
`revision`. The two times are canonical instants. Delivery includes
the observer's delay. The integer sequence and revision must be
representable as Millrace integers. The reader enforces any finer
batch restriction before constructing the item.

```millrace
func sum_midpoints(pos quotes: view Quotes) -> rational
{
    let series = prices(quotes);
    let mut total: rational = 0;

    for row in observations(series)
    {
        total += row.value;
    }

    return total;
}
```

Consume keys in ascending event time and sequence order, once per
visible key. Choose the most recent eligible revision before applying
projections. Stopping early leaves later payloads unevaluated. Copying
the iterator preserves its logical position. A private seek hint makes
sequential traversal linear, with a binary search after a rewind. Each
inspected version consumes work budget. Study evidence retains a record
of each successful read.

### Estimate a declared series from the CLI

```sh
millrace study examples/north/north.mr Valuation --estimate forecast.history.price --format json -o fit
```

This mode uses the checked study as the scope for a historical fit.
It runs only the named training projection. It does not evaluate the
other study cases or assert their conclusions. Specify a sample,
partition and numerical payload column in that order. The inclusive
knowledge cutoff defaults to the last whole tick before the partition
ends. `--as-of TICK` changes that cutoff without changing membership
bounds. A late revision never creates an additional return. A realized
price also needs its economic timestamp at or before the cutoff.

The estimator fits independent Gaussian log increments of positive
prices with a common per-second drift and variance. It rejects duplicate
economic times, nonpositive prices, insufficient data and degenerate
fits. The reported standard errors use inverse expected information
under that model. They do not account for misspecification, temporal
dependence or selection.

The terminal report, JSON and JSON Lines summarize the fit.
`-o DIR` publishes estimates, a 2 by 2 covariance table, exact members
with their selected publication and revision, and standardized
innovations. The source type in the manifest identifies the storage
scale of member numerators and denominators. The covariance order is
log drift then volatility. See the [North tutorial](../../examples/north/README.md).

### European option chains

`std.finance.pricing` supplies `EuropeanQuote<C, A>`, `EuropeanChain<C, A>` and
`EuropeanTerms<C, A>`. Bind one economic tick as a training partition
and supply a closed terms record. Both currency and underlying must
match. The host checks the standard module identities before decoding
terms. A locally substituted standard module is ineligible for this
operation. The spot must be positive and exact in whole storage units,
up to 2^53. The terms also declare continuously compounded annual cash
and dividend rates, an elapsed time to the independent event, its
pricing probability and a nonempty list of instrument sequence keys
withheld from every fit. These are explicit inputs to the pricing law.
The host never substitutes a historical estimate for any of them.

`Training::calibrate` evaluates the named terms, prepares the synchronized
surface, splits out the named keys and fits the candidates in
`EuropeanTerms.valuation_specs`. The first candidate is the control.
With one candidate the paired control is its analytic expectation.
In the short-rate comparison each candidate provides its own
deterministic-rate control.

Each entry is a `ValuationSpec` record with bounds, starts, tolerance,
an evaluation budget and ordinary functions. The qualified expectation
function identifies the candidate and must be unique within the study.
The CLI reports fitted candidates under `models`. A study admits
1 to 64 candidates, each with 1 to 16 parameters, 1 to 128 complete starts
within finite, strictly ordered bounds and 1 to 100000 evaluations per
start. Select the least sum of squared authored residuals on training
quotes only. Bind the shared residual to model price, midpoint and half
spread. Validation reports the original price error in half spreads even
when a study changes its training objective. Local sensitivity applies
to additive unit shocks in residual coordinates.

`PricingInputs` contains real coefficients after scale, currency and
instrument validation. The side is +1 for calls and -1 for puts.
Times use ACT/365, rate and dividend are annual continuously compounded
rates and rate_deviation is the standard deviation of the integrated
short-rate shock. The expectation takes named `parameters` and `inputs`.
Realization, density and discount add `uniform` (an open uniform),
`shock` (an independent standard normal) and `rate_shock` (the independent
standard normal for rates, zero when disabled). The residual callback
uses `price`, `midpoint` and `half_spread` as named parameters.
The simulation response is the undiscounted payoff times the positive
numeraire ratio N(0)/N(T) times the nonnegative pricing-to-proposal
density. The author must establish that weighting is valid and that the
expectation represents this integral. Parameter-dependent sampling
branches cannot justify a pathwise derivative. The solver differentiates
the supplied expectation and residual, never the stochastic draw.

Functions must satisfy the [real kernel contract](../design/computation.md#the-real-kernel-interface).
A literal indicator `if condition then 1.0 else 0.0` is admissible for
values. Differentiating with respect to an argument of its condition
is rejected. Parameter indices are zero-based integer constants.
A failed kernel check aborts the study. A solver start that cannot
resolve its optimum remains visible among the attempts.

Expiry is an absolute tick on the chain grid. Time to maturity runs from the
chosen information cutoff on a fixed 365-day year. Prices including
the spot share the physical currency scale. A missing key, stale
expiry, duplicate instrument or inadmissible spread rejects the chain.
`Valuation::simulate` reuses each selected pair of fitted laws, couples
their event and Gaussian draws by instrument and returns the analytic
values alongside paired estimates and standard errors. An unsuccessful
fit produces no simulated price. The fixture in
[North](../../examples/north/north.mr) uses a scheduled regime change
after 73 days, with two contracts reserved for validation.

### Frozen walk-forward forecasts

Use `--estimate SAMPLE.HISTORY.COLUMN --score OUTCOMES` with a
`std.forecast.ForecastSchedule` named `schedule` or supplied via
`--schedule NAME`. Both partitions must use the same source. The
training window must end by the start of validation or holdout.
Each horizon specifies its exact economic anchor, the decision instant
and a later outcome. Consecutive return intervals may touch.
An outcome already visible at the decision fails the study even if
a correction later supersedes it. The estimation vintage must be
available by every decision. The checked schedule can also specify a
scoring instant before the final label is published.

Freeze one fit. For elapsed seconds t from anchor to outcome, predict
the mean log increment as drift times t. Report process standard deviation
as volatility times the square root of t and the estimated drift standard
error times t separately. A later prediction may use a previously
published outcome as its anchor. Outcomes cannot change fitted parameters.
Read the selected outcome vintage at the scoring instant and retain the
anchor vintage known at prediction. Compare squared log errors with the
zero-increment forecast on the same pairs. Missing anchors and outstanding
labels are reported separately and never counted as zero errors.
Zero scored cases have no mean squared error. The report makes no
independence claim. See [North](../../examples/north/README.md).

### Transaction and recording providers

The Rust extension boundary is `millrace_import::provider`.
Check native ordering, cancellation, consistency, projection, seek
and replay through `Capabilities` and `Requirements`. Requirements
apply to the upstream source. Replay of a completed local recording
does not require native replay at the source.

* Implement `Transaction` to append projected columns from a single
  database snapshot. Pin provider, transaction and query in the revision.
  Each call supplies at most the batch row limit and must append the
  same count to every projected column. A zero count ends the cursor.
  A changed revision or malformed batch discards the entire projection.
* Implement `Feed` to receive packets for a finite recording identified
  by a trusted revision, length and SHA-256 digest. `Capture::record`
  verifies offsets, prefix bytes, total bytes and content before returning.
  Reconnects and fully repeated packets consume a shared retry budget.
  Transport duplicates with identical bytes are harmless. Duplicate
  **economic rows** are still subject to the normal snapshot checks.
* Persist the captured bytes and the trusted manifest separately.
  `Capture::restore` validates the recording before offline replay.
  `replay` shares the verified buffer and uses the same decoder, mapping,
  value checks and point-in-time selection as the file path.

Byte limits apply to encoded recordings. Typed projections share the
row, cell and batch limits. Providers own their internal buffers and
must honor cancellation while blocked. The repository exercises a test
database cursor and a disconnecting feed in memory. Production adapters
are external to these interfaces.

### Parquet window planning

For a partitioned study the host reads the enclosing economic interval
of all requests for that source once. One unrestricted observation
disables this optimization. Training includes the other declared
partitions on that source in the same sample so that scoring can reuse
the pinned snapshot. Access checks still restrict each actual view.

`millrace_import_parquet::Window` skips a row group only when exact,
nondeprecated statistics on the nonnegative integer event column prove
it lies outside the half-open interval. Optional columns require evidence
of no nulls. Missing statistics fall back to decoding the event column.
Each candidate group uses one bit per row to apply the actual interval
before storing payloads. Competing revisions share event time and
survive together, even across row groups. Never push a payload test
ahead of vintage selection. Row and cell budgets must fit each candidate
group as well as the cumulative retained rows. The compressed input
still uses the capture byte budget. `without_pruning()` exercises the
same residual selection independent of statistics.

### Bounded file access

The host keeps small files in memory. Above 8 MiB it scans once for
the same physical fingerprint and records a SHA-256 digest per 256 KiB
block. Reads use the original handle and verify each block before use.
The cache holds one latest block. A reader can also hold slices of
earlier verified blocks. A changed uncached block fails the read. No
full-file copy or temporary file is necessary. A changing file during
the initial scan still requires the provider to guarantee a consistent
snapshot, for example by publishing immutable files via atomic rename.

Written studies accept Parquet files up to 16 GiB on 64-bit targets.
Individual byte requests and selected compressed and uncompressed column
chunks have a 64 MiB limit. CSV and the fixed-horizon research adapter
retain the 64 MiB default file budget. Metadata and decoder workspace
remain additional costs. See the [10 GiB run](../benchmarks/history.md).

### UTC-adjusted Parquet timestamps

The host accepts flat INT64
[Parquet timestamps](https://parquet.apache.org/docs/file-format/types/logicaltypes/#timestamp)
in milliseconds, microseconds and nanoseconds for event and availability
columns with `isAdjustedToUTC=true`. These counts use the POSIX epoch.
Decode through the same bounded UTC rules as `std.time.civil` before testing
an economic interval. Local readings cannot supply an instant without
an explicit zone and ambiguity policy. An unannotated integer is already
a tick on the configured timeline. INT96 and local timestamps are rejected.

`millrace_host::snapshots::utc_clock` builds a reader clock from a
`Coordinate` origin and a `Grid`. The shipped written-study binding
selects its provider granularity and the canonical uniform origin.
Off-grid values fail. Rust callers can select a finer grid and a nearby
origin. The projection fingerprint includes the origin, step, coverage
and effective leap dates. Row-group statistics in physical timestamp
units never compare directly to study ticks.

A split coordinate stores signed whole seconds and an exact fractional
remainder in [0, 1). For example −0.25 has whole seconds −1 and fraction
3/4. The split exists at conversion boundaries. The projected column
retains integer ticks. Conversion rejects a negative relative tick,
a nonintegral tick, an unrepresentable duration or a tick above 2^62.

### Publication streams in dynamic runs

Rust studies pass `millrace::hybrid::Feed` bindings to
`millrace::hybrid::compile`. Each names one observer's route, entity,
snapshot, authority revision, delivery policy, source frequency, half-open
event and delivery intervals, and a typed projection in route field order.
Compile against the current permissions again before restoring a run.
The manifest pins the full snapshot, policy, selected intervals and mapping
even if a particular correction has no effect on a model output.

The feed emits every authorized version, including intermediate corrections.
Its key identifies a single occurrence through those revisions. Delivery is
the later of publication and authorized receipt, including batch order.
A correction can affect subsequent decisions only. The event describes a
fact already effective at delivery. Represent a future announcement as a
distinct fact occurring when announced. For latest eligible values instead
use the view selection operations.

The current adapter takes unordered routes with dimensionless integer,
Boolean or exact rational fields. Converting a decimal input to a floating
process rate requires an explicit `approximate` field. Source and scenario
frequencies must agree. Each required feed must deliver at least once.
Reject nulls, conflicting static inputs, gaps or overlaps between adjacent
bindings on a route and exhausted candidate-cell budgets. The dynamic
checker still enforces the route, ordering, occurrence and write rules.
A bounded scan prepares one shared schedule. Rejected trials cannot consume
it. Time integration stops at the next delivery before the handler changes
a process value or rate.

The executable example in
[publications.rs](../../crates/millrace/tests/processes/publications.rs)
uses 256 ticks per second. A rate of 2 changes to 4 at tick 3, batch 1
even though the source published the correction at tick 2. A delivery at
the exclusive end (tick 6) is excluded. At tick 8 the integral is
`(2 * 3 + 4 * 5) / 256`. The same publications split a joint run with
diffusion, compound Poisson, Lévy and history-dependent dynamics.

### Historical membership and vendor identities

A Rust host freezes a sorted list of permanent keys with
`millrace_data::Registry::freeze`. Assign one `Namespace` per issuing
authority and nominal kind. Permanent keys must never be reassigned.
A `Crosswalk` maps each provider's text or integer codes to compact local
indices in that specific registry. Multiple codes can identify the same
member. The host resolves codes once on import through `Role::Identity`.
The capture pins the whole registry and mapping, including unused entries.
Unknown codes and null keys fail preparation. Supply the rows in order
of the resolved keys, then event, sequence and revision.

Use `Observation::member` on a permitted row to obtain a portable identity.
`asof_member` and `window_member` reject incompatible namespaces. A member
without visible data in the target gives the same answer whether absent
from that registry or still awaiting delivery. The host keeps the registry
and its size outside the view. Ordinary numeric entity keys have no shared
namespace and cannot participate in these joins.

`View::section` selects one latest visible row per entity at the economic
instant. To account for changing membership, call `membership.panel`
with the Boolean active column and the measurement view, on a shared tick
grid. Both use the earlier knowledge boundary. Each active member produces
a pair of membership evidence and optional measurement evidence. A missing
quote stays in the population. A delayed delisting changes the population
only once it is known and effective. Both operations stream results in
permanent key order with a shared work budget. See the
[CSV and Parquet example](../../crates/millrace-host/tests/snapshots/identities.rs).

### Walk-forward validation

Pass a `std.forecast.WalkForward` value to the same `--schedule` option.
`rolling(checks, width = 7 days)` and `expanding(checks)` take an ordinary
forecast schedule. Both accept a nonnegative `gap`. The two declared
partitions must be adjacent, in order, training then validation. A final
holdout forbids refitting. Use an ordinary `ForecastSchedule` for that
comparison. The seed estimate at the selected training cutoff is reported
separately when refitting.

Each fold ends inclusively at its anchor minus the gap. A rolling interval
excludes its lower endpoint. Clip to the original training start and
restrict all observations to the decision vintage. This admits completed,
released validation prices for later fits. Forecast horizons cannot
overlap. The scoring vintage cannot supply any input to a fit. The work
limit counts the seed and all fitted observations together. The export
records half-open tick bounds, cutoff, counts, parameter estimates and
inverse information diagonals per ordinal. The
[North example](../../examples/north/README.md) compares both schedules.

### User-defined scalar objectives

Use `--estimate sample.partition.column --objective name` to minimize a
loss over the authorized training rows. The name resolves to a closed
`std.estimation.ScalarObjective<T, P>`. The host requires the exact input
type `T` and a real scalar parameter `P`, optionally with units. The
ordinary noncapturing function takes named `trial`, `observed` and
`elapsed` parameters. It receives the trial parameter, one
observation in its declared type and an exact elapsed duration from the
left edge of the sample. It returns a finite dimensionless real. The
function receives no provider handle or holdout. Its own preconditions
and postconditions apply on every call.

The solver assumes a strictly unimodal sum on the finite closed
interval. It visits both endpoints, then uses golden section search.
Sum in event order with compensated addition. The tolerance is an
absolute bracket width in the same units as the trial. A flat search,
invalid settings, arithmetic failure, violated contract, exhausted
budget or cancellation blocks publication. The command shares a
100 million unit VM work allowance across all trials in addition to
the per-call limits. A finite search cannot certify global unimodality.

Report the fitted value, bounds, active endpoint, loss, numerical width,
function evaluations and work. Numerical fields use storage units.
The JSON parameter type carries the scale. Save `estimates` and
`members` for the fit and its input evidence. Use the same `--bundle`
option to preserve the objective and replay the recorded job. The
Gaussian forecast schedule expects log-increment parameters, so
`--score` and a custom scalar objective are mutually exclusive.

## Forward curves and paired pricing restarts

`std.finance.pricing.ForwardStrip<C>` supplies the forward rates for a
`EuropeanChain<C, A>`. Both samples must select the same single valuation
tick, cutoff and clock. Each visible segment carries start and end ticks
and signed integer basis points. Ordered segments must cover the interval
from valuation through the last required expiry without gaps or overlaps.
Use exact basis-point ticks until the final division for each expiry.
The selected curve supplies the zero rate throughout quote validation,
fitting, scoring, and simulation. The scalar rate in `EuropeanTerms`
applies when no strip is selected.

With `--rates SAMPLE.PARTITION`, `--rate-model NAME` evaluates a
`std.finance.pricing.HoLee` constant or nullary function. Pair each fitted
law with itself under the simulated short rate. See the [North
walkthrough](../../examples/north/README.md#replace-the-observed-forward-path-and-resume).
For calibration, `--pause-after N` and `--save PATH` must occur together,
with N positive and strictly below the requested path count. A paused
run publishes no results dataset. Resume with identical sources, inputs,
valuation settings and seed. Both market snapshots enter the replay bundle.

## Ordered iterator queries

`std.queries` accepts the ordinary iterators from `std.iteration`,
including `observations(source)`. Resolve permissions and revisions
before filtering. A rejected new version cannot reveal an older one.

```millrace
func above(context: rational, item: Observation<rational>) -> bool
    = item.value > context;

func payload(pos item: Observation<rational>) -> rational
    = item.value;

func total(pos source: view dataset<rational>, threshold: rational) -> rational
{
    let rows = observations(source);
    let selected = filter_with(rows, context = threshold, keep = above);
    let values = map(selected, apply = payload);

    return sum(values);
}
```

The callbacks for `filter` and `map` take a positional `item`. The
`filter_with` callback takes named `context` and `item` parameters. They read only enough input
to produce the requested output. `steps` pairs each item with the
successor state so a user-defined operator can resume exactly there.
`first` stops after one result. `last` exhausts the input. Both return
a nullable item. When absence itself is an item, inspect the nullable
step directly to distinguish it from exhaustion.

`fold(rows, initial = seed, update = step)` passes named `previous` and
`item` arguments to the update function in order. `count` counts all items including absent
values. `sum` starts at the typed additive zero. Arithmetic failures
propagate. `mean` uses exact rational quantities. `mean_real` uses
compensated summation for real quantities. Both retain units and give
`none` on empty input. Each new traversal starts at the initial state.

### Grouping and indexed joins

Import `std.grouping` with `std.collections` and `std.iteration`.
All key comparisons follow [collection equality](types.md). Supply a
function of one positional `item` for `key_of`.

- `group_by(source, key_of = key, initial = seed, update = step)` calls `step(previous = state, item = row)`
  in input order. The result is a map in first-key order. Each entry holds
  an `Indexed` record whose `value` is the accumulated result. This keeps
  an absent accumulator distinct from a group with no rows. The initial
  state applies only on the first occurrence of a key.
- `index_by(source, key_of = key)` consumes the source once and requires
  unique keys. Duplicate keys fail even when the payloads are equal.
- `join(source, index = lookup, key_of = key)` is a lazy inner join. It preserves left
  order and duplicates and pairs each matched left item with the single
  indexed right item. Both `left` and `right` retain their original
  types, including both stamps when joining observations. For an outer
  lookup use `index.get(key)` and handle `none`.
- `lag(source, offset = n)` counts backwards from the last item, which has
  offset zero. Retain at most offset plus one items. Reject negative
  offsets and return `none` for insufficient history.

These operators run on already authorised iterators. They confer no
ability to request earlier vintages or grant access to either input.
Joining two times does not define a new time coordinate.

### Explicit materialisation

`std.queries.collect(source)` drains an iterator into a sequence in
traversal order. Keep duplicates and absent items. An absent step
terminates the operation. `sort(source)` accepts ordered numeric
quantities and returns a stable ascending sequence with the same units.
Sort after visibility and revision selection. Sorting changes traversal
order only. It cannot change event, sequence or delivery identities.

Both operations retain the complete output. Charge every step and each
appended item against the caller's work limit. Sorting a nonempty result
of length n additionally costs n times the bit length of n. A failed
callback, invalid numerical value or exhausted budget publishes no partial
sequence. Prefer a fold or first match when only a scalar is needed.

### Keyed selections and publication history

`std.observations` supplies these functions on both named and structural
views. Invoke them from a selector with the authorised view as its first
argument.

| Expression | Result |
| --- | --- |
| `exact(rows, event_time = instant, sequence = 42)` | Latest visible version at precisely that event instant and sequence 42. A time between grid points has no exact match. |
| `fresh(rows, event_time = instant, max_age = 20 milliseconds)` | Latest eligible event in the closed interval from the stated time minus the age through that time. |
| `observations(rows)` | One latest eligible version per logical key in economic order. |
| `revisions(rows)` | Every eligible version in event, sequence and revision order. Each item retains the time of its own delivery. |

Negative ages or sequences violate the precondition. A missing, withheld
or stale match returns `none`. Use `.required()` for a mandatory lookup.
A zero age permits any sequence at the exact instant. An enclosing
half-open window still excludes its right endpoint. These operations
never change the knowledge boundary. Advancing the revision iterator
cannot reveal a correction whose delivery is still pending.

### Resampling and reconstruction

`std.observations.resample(series, grid = times, max_age = 5 seconds)` accepts
a structural view and any iterator of instants. It yields one
`Resampled<T>` per request in supplied order, including duplicates.
`at_time` is the requested instant. `value` is the last eligible value
at or before that instant, allowing an age of exactly five seconds here.
An unavailable or stale result is `none`. Count these before excluding
them. Each request independently narrows the original view's knowledge
to the earlier of the existing limit and that instant.

For retrospective analysis, `interpolate(series, at_time = t, decision = cutoff,
max_age = 5 seconds, lookahead = 6 seconds)` requires a rational series,
nonnegative age, positive lookahead and a decision at or after `t`.
It scans the visible interval `[t - max_age, t + lookahead)` in key order.
At an exact hit it returns the first sequence at that instant as both
endpoints. Otherwise it takes the last earlier row and first later row
and linearly interpolates by elapsed time, preserving units. Both events
must have occurred by the decision and be available within the narrowed
view. A missing bracket gives `none`. A successful `Reconstruction<U>`
retains both stamps alongside the exact value. Report it separately
from observations at `t`. Its publication cannot precede either delivery.
For example, quotes of 100 at second 10 and 110 at second 20, published
at 12 and 21 respectively, reconstruct 105 at second 15 only from
second 21 onward. A correction to 114 at second 25 changes a new
reconstruction to 107 while the earlier vintage still gives 105.

## Record validation in numerical studies

A fit against one numeric field still constructs a logical observation.
Apply the payload record and quantity contracts to the selected vintage
before reading its value. This covers historical estimation, user losses,
option chains, each validation refit, forecast anchors and scored labels.
Validate a scoring label only when the evaluation requests it. A later
correction cannot retroactively repair or invalidate an earlier fit.
Structural decoding checks remain mandatory throughout the input scan.

The binder emits the same field checks as a written constructor. The
study host passes individual fields in declaration order, with one VM
worker and argument buffer per projection. A projection shares a limit
of 160 million work units across its row checks, including validation
folds. The per-activation limits still apply. Unconstrained payloads
skip this step. Lower-level Rust builders accepting a raw snapshot and
column IDs must supply their own schema guarantees. Use the checked
projection when consuming written contracts.

## Registered threshold research

A rule's optional `trust` record supplies `expires`, `withdrawn` and
`revisions`. The two cutoffs are exclusive knowledge times. They preserve
the historical answer before withdrawal, independently of the economic
interval. Each entry in `revisions` pins a named dependency to the revision
used at issuance. A consumer of an attestation must pin it. Changed or
withdrawn evidence invalidates downstream reliance until re-established.

Declare precomputed predictor uses in the job's `feature_fits` array.
Each entry identifies the decision, selected feature revision and named
fit, for example `{"decision":10,"revision":1,"fit":"limit"}`. The fitted
transform must be frozen by that decision. Its training inputs also
consume their own transforms. Cycles, missing parents, stale revisions
and late labels invalidate the study before publication. A detached
number cannot certify the history of external preprocessing.

The threshold research manifest accepts a `registration` object.

```json
{
  "series": "plant-a.shift-outcomes",
  "protocol": "shift-speed-2026-12",
  "authority": "plant-a release register, revision 4"
}
```

Set `MILLRACE_HISTORY` to an existing private directory shared by all
processes that analyse the series. Use a filesystem with exclusive file
locks. The series identifies original outcomes across renamed predictors,
revisions, exports and recipients. The authority is accountable for that
identity and prior external use. The executable never chooses a storage
path from a submitted manifest.

A registered attempt reserves decision plus horizon for **all** its
labels before scoring. The history records observer and request digest,
including protocol, job and source. A conflicting holdout receives
`reused` and descriptive losses only. An identical request retains its
original classification. A damaged history blocks scoring. Keep this
directory independent of run checkpoints. Copying or deleting the
directory breaks continuity. Registration describes local exposure under
the declared identity and does not attest to outside history.

Without registration the report says `untracked` and withholds the
confidence bound and improvement claim. Counts and effective sample
size still describe the submitted design.
Within one declared independent block, overlapping labels are allowed.
An overlap across blocks invalidates their declared independence.

Use `"memberships": {"subject:desk-4": [10, 12], "shock:opening": [12, 14]}`
to declare shared subjects, shocks and other dependence groups. Each
key identifies one group across series and observers. List actual
decisions once in increasing order. A group cannot span training and
holdout or two independent units. Registered uses also reserve those
identities across different outcome series. A failure during reservation
can spend access, but no result is released until all reservations succeed.

### Prediction loss equivalence

The optional manifest field `equivalence_margin` gives a prespecified
absolute difference in expected error rates, strictly between zero and
one. For example, 0.02 means two percentage points. At each planned
look the same simultaneous interval now supports both the improvement
and equivalence decisions. Charge each tail half the family alpha.
Report `equivalent_loss` as true only when the interval lies strictly
inside the symmetric margin. False means insufficient support. A null
means the comparison was absent or the confidence bound was withheld.
This tests predictive loss against the majority-training baseline.

### Offline threshold research

```sh
millrace research examples/research/credit.mr --bundle credit.mrb --emit proxy.mr
millrace research credit.mrb --verify-source proxy.mr --format json
```

Keep bundles private. They include the source modules, manifest and all
submitted observation vintages. External CSV and Parquet inputs are
staged once and read from that snapshot. The same executable must
reconstruct the complete finding, including generated source and active
trust records, before publishing it. Code without an explicit origin
uses the declaring module as its portable source label. A replay accepts
no replacement source, manifest or observation path. Use trusted archives.
Checksums establish agreement with a rerun, not authorship.

The emitted module identifies the active premise register, selection
context and fit records. Its hypotheses describe the simulated mechanism.
The marker alone never grants evidence. On replay, `--verify-source`
requires the entire file to match the regenerated module byte for byte,
including comments and line endings. An edited copy remains a separate
program. It cannot inherit the original empirical finding.

Registered replay requires the recipient's history. A reused finding
stays descriptive in an empty history. A previously registered result
that conflicts with the recipient's prior exposure fails verification.
All reservations precede publication, so interruption can consume a
reservation. Retry the identical request. Each file or directory is
published separately without overwriting an existing destination.
This does not synchronise disconnected histories outside this import.

CLI hosts use `MILLRACE_HISTORY`. Library hosts pass their own trusted
directory, optional replay seal and cancellation token in
`millrace_frontend::research::Control` to `Workspace::run_research`.
The convenience entry points supply no history and reject a registered
score that needs one. Cancellation while waiting for the lock or scanning
history stops before writing a frame. Once appending begins, finish
the frame before observing cancellation again.

### Frozen calibration records

A threshold study that supplies a rule's `calibration` must resolve that
name in its manifest's `fits`. For example, take the
[credit manifest](../../examples/research/credit.json). Set the first
rule's `available` and both context times to 9, set that rule's
`calibration` to `"limit"` and add the following member.

```json
{
  "fits": {
    "limit": {
      "method": "integer ceiling",
      "frozen": 9,
      "parents": ["balances"],
      "inputs": []
    },
    "balances": {
      "method": "maximum balance at approval",
      "frozen": 7,
      "inputs": [
        {"decision": 6, "feature_revision": 1, "label_revision": 1}
      ]
    }
  }
}
```

Every active fit needs a method and at least one input or parent.
Input decisions are strictly increasing members of this dataset. Select
the feature revision visible at the decision. Include `label_revision`
when the fit uses the outcome. It must match the published revision at
freeze time for the decision plus horizon. A fit must freeze before the
split and by every consumer's cutoff. Reject missing, cyclic or late
ancestry before evaluating the model. The report retains the active
records. Changing 6 to 8 requires an outcome at 9, after the parent froze.
Changing it to 10 crosses the split. Both produce MR-D005.

This checks the supplied dependencies. The external producer remains
accountable for the method, value and completeness of that description.
A copied integer alone provides no evidence about how it was obtained.

### Planned looks

A registered manifest may specify `"looks": [6, 12]` for twelve holdout
decisions. Use positive, strictly increasing cumulative counts ending at
the full size. Require complete observations and either independent
decisions or whole independent blocks. A look cannot divide a block.
The procedure operates on prefixes of **one frozen vintage**. The looks
do not represent historical releases at earlier vintages.

For N decisions with independent block sizes b, use effective size
N² / Σ b². A single independent decision has block size one. Each paired
loss improvement lies in [−1, 1]. Split the one-sided error probability
equally over every candidate and every planned look. For candidate family
F, L looks and effective size n, the radius is
`sqrt(2 * (ln(F * L) - ln(alpha)) / n)`. Stop at the first mean gain
strictly above that radius, otherwise at the last look. The bound concerns
the mean expected improvement over the evaluated prefix under the stated
independence assumptions. It gives no guarantee about later observations.

The report's `family` counts candidates including prior trials.
`planned_looks` records the full schedule. The evaluated score records
the adjusted family and each reached look with its gain and radius.
The reservation covers the entire schedule even after early success.
Reused outcomes receive a descriptive full-sample comparison with no
stopping decision, effective sample size or confidence radius.
