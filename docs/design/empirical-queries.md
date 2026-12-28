# M10.6a · Data, visibility and queries

[Decision record](empirical-language.md) · [Time and clocks](empirical-time.md) ·
[Provider and replay requirements](empirical-data.md#typed-snapshots-and-bindings)

**Design for implementation.** The examples describe prospective Millrace
source. See [views and query composition](#views-and-query-composition)
for the intended syntax and [evaluation boundaries](#evaluation-boundaries)
for the interpretation of combined results.

## Schemas and sources

A reusable, importable `dataset` names a schema. Use a colon before the
payload. Declare the logical key, event or effective time, earliest source
availability and revision role in the schema. Publication, receipt and
other source-specific timestamps can be ordinary additional fields.
Keep instrument identity distinct from a quantity of the instrument.

```millrace
dataset Quotes<C: Currency, A: Instrument>: Quote<C, A>
{
    key sequence: int;

    time timestamp: Instant;
    available published: Instant;

    revision version: int;
}
```

An experiment or reusable scenario binds a physical source with `data`.
Models accept ordinary typed `obs` ports and remain independent of provider,
file path and storage layout. Use `bind` to supply an observation, including
a selection re-evaluated at the permitted decision boundary. Keep fixed
parameters, observations, derived values and random drivers distinct.

```millrace
const bid_column = "bid_px_" + "00";

data quotes: Quotes<SEK, North> =
    Parquet("data/north.parquet")
{
    sequence: "sequence_number";
    timestamp: "ts_event";
    published: "ts_recv";
    version: "revision";
    bid: bid_column;
    ask: "ask_px_00";
    bid_size: "bid_sz_00";
    ask_size: "ask_sz_00";
}

bind market.quote = asof(quotes, now);
```

The source in this example uses receipt at the feed as the earliest
available publication to this study. Verify the provider's actual meaning
and units. A column name cannot prove an availability claim. A nullable
selection requires an optional port or an explicit policy for absence.

Resolve locations relative to the study or an explicit root. Allow physical
overrides while retaining logical names. Pin actual contents, partitions,
mapping, encoding, vintage, time conventions, permissions and transformation
revisions. Keep credentials outside reproducible artefacts. Prefer Parquet,
support CSV and memory through the same provider contract and keep reader
details out of the model. Test replacement of a file at an unchanged path.

## Encodings and identity

Use the same `mapping` construct for external enum encodings and schema
column correspondence. Use `via` to select a mapping, leaving `using` for
imports. Keep inline column mappings available. Map matching names directly
where unambiguous and allow explicit overrides. A column target is a string
literal or a named string constant. Reject an inline computed expression
even if it could be folded. Define such expressions in a constant first.

```millrace
enum OrderSide
{
    Buy;
    Sell;
}

mapping VendorSide: OrderSide
{
    Buy: "B";
    Sell: "S";
}

mapping VendorOrders: Orders
{
    timestamp: "ts_event";
    side: "direction" via VendorSide;
    quantity: "size";
    price: "px";
}

data orders: Orders =
    Parquet("market/orders.parquet") via VendorOrders;
```

An enum encoding covers each member exactly once with distinct constant
values in one string or integer domain. Reject duplicate codes, mixed
domains and unknown incoming codes by default. An explicit `Unknown`
member is an ordinary category with its own code. It does not silently
catch malformed values. Different providers can encode one logical enum
differently. Keep transformations outside column mappings.

| Domain | When membership is known | Representation |
| --- | --- | --- |
| Closed `enum` | Compilation | Compact nominal variant, separate from external code |
| External identity domain | Preparation | Frozen typed dictionary with stable identifiers and compact local codes |

Resolve high-cardinality identities such as companies and accounts once
during preparation. Ordinary simulation cannot add members. No repeated
string decoding or hashing in the numerical loop. Pin dictionary identity
and crosswalks. Two snapshots using the same local integer for different
companies must never match by accident. Verify shared domains before
joining. Future membership, dictionary size and code assignment must not
reveal hidden information. A live issuer of new identities would need a
separate capability. Its semantics are outside this decision.

## What an observer can know

| Role | Meaning |
| --- | --- |
| Event time | When a fact occurred or takes economic effect |
| Publication | When its source released it |
| Reception | When a particular recipient received it |
| Availability | Earliest permitted use by this observer after source, delivery and processing constraints |
| Revision | Version of one logical observation |
| Decision | Observer's current economic instant and ordered batch boundary |

A source supplies a lower bound on availability. Permissions, routing,
stochastic delays and processing can restrict it further for each observer.
At equal ticks require authorised delivery before use, following batch
order. A derived result inherits the latest required availability and the
restrictions of all its dependencies. Check counts, exclusions, ordering,
membership and failed lookups as well as payloads.

For an ordinary point-in-time query, restrict by permission, observer
knowledge and the requested economic interval. Choose the latest eligible
revision per logical key, reject unresolved ties and then apply selection
and aggregation. Preserve distinct same-time events by sequence identity.
An explicit revision history can expose older eligible versions. It cannot
expose a later revision before delivery.

**Event time and knowledge time are independent.** A dividend announced
today for payment next month can appear in a future window of known
announcements. The eventual payment is a separate observation. Conversely,
a correction received today about yesterday's trade must not affect a
replay of yesterday's decision.

For example, assume a quote occurred 20 ms ago, reached a fast consumer
10 ms ago and was corrected 2 ms ago. A query today for event times up
to `now - 5 milliseconds` could see the correction. A consumer whose
knowledge is delayed by 5 ms still sees the initial quote. Lagging the
event cutoff alone cannot implement that delivery rule. Test both cases
and a delayed delivery at the same tick in a later batch.

Use `known_at` to choose a knowledge cutoff explicitly. For example,
`inflation.known_at(april_20).asof(january_31)` asks what the observer
could reconstruct by April 20 about the period ending January 31.
Resolve the eligible vintage before projecting the value. Preserve the
knowledge dependency through subsequent computations. A later cutoff
cannot widen an already restricted view or bypass delivery, permissions
or sample restrictions. A retrospective reconstruction needs a source
authorised for the requested cutoff.

Use the [January release control](empirical-data.md#what-a-model-can-know).
On 31 January no value is visible. After the 14 February release the
value is 2.3%. After the 14 March revision it is 2.1%. Editing only the
March revision must leave February's decisions, counts and diagnostics
unchanged. A provider with only the final value cannot reconstruct this
history. Reject a required point-in-time guarantee without evidence.

## Absence and failure

Use [Bray-style nullability](empirical-language.md#nullable-values) rather
than adding a parallel optional container.

| Situation | Outcome |
| --- | --- |
| Optional lookup has no eligible row | `none`, including when invisible rows exist |
| Eligible row has an absent nullable field | Present record with `none` in that field |
| Required source field missing, invalid encoding or unit mismatch | Diagnose as early as known, before exposing bad data |
| Required lookup cannot be satisfied | Apply an explicit permitted policy or fail before dependent commit |
| Statically illegal information flow | Compiler error at the dependency and binding |
| Overflow or contract violation | Preserve the numerical or contract failure |

Declare policies for stale, duplicate, irregular, missing and out-of-order
observations. Record explicit exclusions, bounded carry-forward, resampling
and interpolation with assumptions and counts. Keep diagnostics and
evidence within the reader's access rights. Distinguish an ordinary
negative research outcome from an invalid experiment.

## Research contexts

The researcher declares the split and the role of each selection.
The compiler checks dependencies against those declarations. Never guess
the role from a function name, a statistical operation or a date range.
This must work even when the entire fitting procedure is an ordinary
user function. Whether estimation merits its own language construct
remains undecided.

| Context | Permitted evidence |
| --- | --- |
| Causal | Information available to this decision and observer |
| Retrospective | Reconstruction under an explicitly chosen knowledge cutoff |
| Evaluation | Outcomes or withheld targets used to assess a fixed prediction or decision, including quotes already public at valuation |

**Causal default at decisions.** Simulated actors and mechanisms making
economic decisions use the observer's knowledge at the decision boundary.
Reusable models take their context from their bindings. Pure functions
propagate dependencies from their inputs. The same model can reconstruct
history with a later vintage selected by `known_at`. Report that result
separately and prohibit it from influencing an earlier causal decision.
Evaluation requires explicit access to the relevant outcomes.

### Explicit research samples

Use `sample` for empirical selections as well as stochastic draws.
The existing draw declaration samples a distribution. A research
declaration assigns observations to explicitly chosen roles within a
procedure, fold and claim. Keep the underlying dataset neutral.

Group related selections in one named declaration. Each member has the
form `name: role = selection;`. Names are unique within the declaration.
Roles can repeat. The researcher chooses the selections and boundaries.
For this example the windows include the lower bound and exclude the upper
bound.

```millrace
sample forecast
{
    history: training = prices.window(start = first, end = pivot);
    recent: training = prices.window(start = pivot, end = split);
    tuning: validation = prices.window(start = split, end = freeze);
    unseen: holdout = prices.window(start = freeze, end = last);
}
```

Refer to `forecast.history` and `forecast.recent` separately. The shared
`training` role neither merges them nor establishes disjointness. A role
is not a member name. Selections can use instruments, entities or other
criteria. The stochastic declaration still uses `sample name: Type = ...`
with a coupling rule.

| Check | What can go wrong | Required evidence |
| --- | --- | --- |
| Observation overlap | Two partitions contain the same protected target under different aliases or revisions. | Compare logical identities through pinned sources, projections, revisions and joins. |
| Information overlap | Training uses a normaliser fitted on the full dataset, including protected outcomes. | Trace the inputs to preprocessing, selection and prediction, including control flow and membership. |
| Outcome overlap | A January 31 training example requires five days of returns for a predictor frozen on February 1. | Check label horizons, delivery times and any declared exclusion interval. |

Apply each check to the protected observations and uses within its scope.
Disjoint row identifiers alone cannot satisfy all three checks.

- Permit shared eligible inputs such as a spot price common to several
  options when withholding particular option quotes. Keep those targets
  out of fitting and selection even when already public. A validation
  outcome can guide selection within the procedure. A protected final
  outcome cannot. A later walk-forward fold may train on earlier
  validation results once available, respecting the final holdout.
- Require an explicit boundary for the result being evaluated. Include
  exclusions, negative lookups and cached computations in the checks.
- Reject every statically detectable violation as a compiler error.
  Show the declared restriction and dependency path to the offending
  use. Check actual row overlap and availability during preparation
  when the source supplies the evidence. For dynamic facts enforce the
  rule before the dependent decision or evaluation. Never silently
  downgrade an invalid independent test to an exploratory finding. If
  neither proof nor a later enforceable check is possible, reject the use.

An authorised exploratory calculation can inspect a later outcome.
Reusing it to choose a predictor for an independent test on that same
outcome violates the declared boundary. Disjoint samples alone do not
prove statistical independence. See the [research controls](empirical-data.md#research-samples).

### Information contracts

Extend the contract system to express restrictions on information flow.
Keep experiment-specific obligations at the use site so that ordinary
functions remain reusable. Mandatory decision and sample restrictions
apply even when an author writes no additional clause.

Accept ordinary clauses, including `ensures`, on `def` and research
`sample` declarations. Make information predicates available on functions,
methods, definitions, outputs, models, actors, mechanisms, samples and
studies. Preserve the subject's ordinary scope and phase rules. Under
[F4](../language/functions.md#f4-contract-subjects-and-placement) a
precondition cannot depend on the result it licenses. A definition has
one `result` in postconditions. A sample has named partitions instead.
Resolve partition names in sample postconditions, including forward
references into the body. Check membership only in the authorised scope.

| Predicate | Obligation |
| --- | --- |
| `depends_on(value, source)` | A direct or transitive information dependency on the designated source contributes to the value or to the choice of value. |
| `depends_only_on(value, a, b)` | Every contributing information source is covered by the supplied allowlist. Accept one or more sources. An unused permitted source is harmless. |
| `disjoint(a, b)` | No protected logical observation belongs to both selections, including aliases and different revisions of one target. |
| `available_at(value, t)` | All required inputs are available to the current observer by the specified boundary. |
| `known_by(value, observer, t)` | Check availability, permission and delivery for the named observer at the specified boundary. Grant no additional read access. |

Use compiler-known identities. These are information-flow facts and
cannot establish statistical independence. A literal adds no observation
dependency. An allowlist cannot launder an inaccessible source through a
local alias. Check the dependencies of guards, selection, exclusions
and membership as well as payloads. Respect proved guards and applicable
assumptions. Discard infeasible paths and retain conditional obligations
for unresolved branches. The branch condition itself remains a dependency.
Do not introduce a separate structural dependency predicate.

```millrace
def parameters
    ensures(!depends_on(result, forecast.unseen))
    ensures(depends_only_on(result, forecast.history, forecast.recent))
    = fit_model(forecast.history, forecast.recent);
```

Here `fit_model` is an ordinary function. The predicate `depends_on`
tests transitive information flow from protected observations into the
result. A reference to the protected selection in this check identifies
the restriction without reading its payload or granting access to it.
Compiling this obligation must never require evaluating a forbidden input.
An absence of evidence cannot establish the negated condition.

For a negative control, select between two fixed parameter sets using
the sign of the mean return in `forecast.unseen`. Reject the definition
even though neither parameter set contains a copied holdout value.
Show the path from the protected return through the mean and branch to
the selected result. Also test a permitted validation-based choice and
a later evaluation of the frozen result against `forecast.unseen`.

Use the [existing discharge rules](../language/functions.md#f5-discharge-and-enforcement).
A postcondition describes the required guarantee. Enforce it as early as
the evidence allows, before the protected result can affect a consumer.
Keep semantic dependency identities separate from runtime scalar layout.

## Query capabilities

Supply selection and transformation operations through the standard
library with ordinary user-defined functions. Keep the privileged
operations for forming an authorised view and accessing storage minimal.
Audit existing built-ins for library equivalents. Preserve the same
visibility guarantees through arbitrary functions and plans.

| Intended operations | Required distinctions |
| --- | --- |
| `exact`, `asof`, `snapshot` | Exact, latest eligible at or before a point, latest per entity. Specify staleness and required versus optional cardinality |
| `window`, `history`, `revisions` | Event interval, visible history, visible versions. Distinguish calendar days, trading sessions and observation counts |
| `first`, `last`, `lag` | Stable order, ordinal offset and optional absence |
| `filter`, `map`, `group_by`, `join`, `sort` | Lazy derived data, keys, ordering, visibility, duplicate and null policies |
| `count`, `sum`, `mean`, `fold` | Scalar or accumulator results, units, empty-input and numerical rules |
| `scan`, `collect` | Incremental stateful transformations and explicit materialisation |

**Planning direction.** Represent the logical query and its dependencies
before selecting physical execution. Keep immutable source snapshots,
indexes and plans shared. Keep cursors, active windows, scratch space and
transition state private to the run where necessary. Key reuse by observer,
permissions, vintage, cutoff and actual dependencies. Prevent widening a
view through joins, caches, state retention, escape or checkpoint restore.

Consider a rolling mean over valid quote midpoints. Test an unoptimised
ordered read against projection, safe predicate pushdown, indexed windows,
fused loops, incremental aggregation, shared results and vectorised plans.
Do not push a filter past revision selection if it could resurrect an old
row. Do not silently change floating-point reduction order, overflow,
diagnostics, provenance or laziness. Measure bounded memory, replay and
work per event under the [cost checks](empirical-data.md#cost-and-replay).

## Views and query composition

Use the prefix type form `view Quotes<C, A>` for authorised observations
of a named schema. Like [Bray's view](https://github.com/lejmer/bray/blob/develop/docs/language/types/type-forms.md#trait-view-type-form),
it restricts what the caller exposes. Bray hides a concrete implementation
behind a trait. Millrace limits the rows and metadata a consumer can see.
The function receives an immutable view with schema, keys and temporal
roles. It cannot recover an unrestricted dataset. No trait witness,
inheritance or mutable borrow is required.

```millrace
func latest_bid<C: Currency, A: Instrument>(
    pos quotes: view Quotes<C, A>,
) -> Price<C, A>?
    = quotes.last()?.bid;
```

Here the bid field is required. The lookup can be absent. Compose queries
with dot calls. [Declared methods](empirical-language.md#type-names-and-methods)
on the view expose the query operations. Use the same compiler-known
catalogue as other built-in type forms to identify their owner.

```millrace
let average = recent.filter(valid_quote).map(midpoint).mean();
```

Keep ordinary functions available. No pipeline operator is needed. Evaluate
the receiver once and preserve the ordinary argument order, contracts,
information restrictions, failure behaviour and logical work charges.
Dot syntax by itself grants no access to the underlying data.

Use [Bray-style lambdas](https://github.com/lejmer/bray/blob/develop/docs/language/callables/lambda-expressions-and-anonymous-callables.md)
with an ordinary parameter list, callable body and independent return scope.
Creating the callable does not run its body. The body can refer to its
parameters, its own locals and visible declarations under Millrace's purity
rules. Reject references to enclosing locals and parameters, including
immutable ones. Pass varying inputs explicitly. Do not construct closures.

```millrace
let valid_quote = lambda (pos quote: Quote<SEK, North>) -> bool
{
    return quote.bid <= quote.ask;
};
```

An enclosing function can pass its local `max_spread` into a lambda.
Passing a value is distinct from capturing a binding.

```millrace
let acceptable = lambda (
    pos quote: Quote<SEK, North>,
    pos limit: Price<SEK, North>,
) -> bool
{
    return quote.bid <= quote.ask && quote.ask - quote.bid <= limit;
};

let accepted = acceptable(current_quote, max_spread);
```

Reject referencing the enclosing `max_spread` directly from the body,
including an implicit capture of an enclosing method's `self`. A higher
order operation calling the lambda must also supply both arguments.
Tests must also reject reading a hidden clock or model input.
Bray gives an omitted result the meaning of its `unit` value type.
Keep result types explicit in examples. Millrace already uses `unit` for
dimensional units and has no agreed equivalent result rule.

### Callable parameters and explicit context

The existing [callable type](../language/functions.md#f1-signatures-and-calls)
already expresses a generic callback with a fixed number of arguments.
The enclosing function binds the type parameters. This example works
with named functions before lambda support.

```millrace
func within(pos item: int, pos context: int) -> bool
    = item <= context;

func accepts<T, C>(
    pos item: T,
    pos test: func(pos item: T, pos context: C) -> bool,
    pos context: C,
) -> bool
    = test(item, context);
```

`accepts(4, within, 5)` produces true and `accepts(4, within, 3)` false.
The same callback shape can take a record of settings as `C`. The caller
supplies one value and the callback receives its fields through that
parameter. No captured environment or variadic generics are required.

Retain F1's agreement with Bray's [parameter rules](https://github.com/lejmer/bray/blob/develop/docs/language/callables/parameters.md)
and [callable conversion](https://github.com/lejmer/bray/blob/develop/docs/language/callables/callable-types-and-values.md#callable-contract-conversion).
Arguments are named by default. Only a leading group of parameters may
allow positional arguments. A `pos` parameter can still be supplied by
name. Positional arguments precede named ones. Evaluate supplied arguments
in source order, even when named arguments reorder the parameters.

Arity, parameter names, positional flags and types must all match,
including the names of positional parameters. Inside `accepts`, the calls
`test(item, context)`, `test(item, context = context)` and
`test(context = context, item = item)` all work. Reject a positional
argument after a named one. Reject renaming `within`'s second parameter
to `limit` or removing its `pos` permission when passing it to `accepts`.

A unary predicate and a predicate taking an item plus context have
different signatures.
The earlier `acceptable` lambda also names its parameters `quote` and
`limit`, so it cannot be passed directly to this particular signature.
Keep this distinction visible in diagnostics and library examples.
Choose consistent callback names for query APIs. Separate fixed-arity
entry points such as `filter` and `filter_with` are one possible spelling.
An arbitrary list of independently typed arguments would require a
separate mechanism for parameter lists.

## Functional iteration

Use the standard library's `Iterator<S, T>`, `Step<S, T>` and `unfold`.
The compiler recognises the canonical iterator declaration as a traversal
source alongside the [existing F2 sources](../language/functions.md#f2-procedural-bodies).
Users define the state and a pure stepping function. No inheritance,
implicit method-name protocol or iteration traits are needed.

```millrace
type Step<S, T>
{
    state: S;
    item: T;
}

type Iterator<S, T>
{
    initial: S;
    next: func(pos state: S) -> Step<S, T>?;
}

func refine(pos state: Duration) -> Step<Duration, Duration>?
{
    if state < 1 second / 32
    {
        return none;
    }

    return Step
    {
        state = state / 2,
        item = state,
    };
}

let intervals = unfold(1 second, refine);
```

Each traversal starts from the same immutable initial value with its own
cursor. Demand one step at a time. The example yields six intervals from
1 second to 1/32 second inclusive. Only the outer `none` ends iteration.
A present `Step<S, T?>` can carry an absent item. A custom type supplies
an explicit adapter. Check independent traversals, nullable elements,
early termination, exhaustion, and a nonterminating source that exhausts
the work budget. An exhausted budget is a failure.

An ordered view permits traversal over eligible rows in its established
order. Conversion to a traversal cannot widen visibility. A bare iterator
does not establish temporal roles, identity, authorisation or provenance.
Keep indexed and columnar view plans available until physical planning.

**Shared execution IR.** Reuse the state-transition machinery for
`unfold` and [observational `scan`](empirical-time.md#observation-and-evolution-clocks).
The former steps from explicit state until exhaustion. The latter consumes
visible inputs and can emit zero, one or several results per input. An
empty emission does not terminate a scan. Preserve demand, validation,
ordering, dependency tracking, work charges and checkpoint state. Keep
mutable cursors out of immutable plans. Compare specialisation and fusion
against a direct loop for allocation and CPU cost.

## Collection keys and traversal

Use immutable `Map<K, V>` and `Set<K>` with deterministic insertion order.
Derive key eligibility recursively at specialisation using the existing
[equality rules](../language/types.md#t1-type-identity). Require stable
equality and a consistent hash. Neither ordering nor a new `key`,
`hashable` or `ordered` generic category is required. Apply the same
equivalence rules to grouping and hash joins. Diagnose an invalid type at
the application and identify the offending nested field.

- Support exact scalars, enums, compatible quantities and points, and
  provider-scoped identities. Preserve domain identity across snapshots.
  For records check every field. For nullable keys distinguish absence
  from every present value. Apply the ordinary shape and element equality
  rules to eligible vectors and matrices. Include shape in the hash.
- For finite real components use exact language equality. Equal values
  must hash alike, including positive and negative zero. Apply the same
  rule to each complex component. Warn about likely accidental exact
  grouping of approximate computations. Make intended rounding explicit.
  Never replace equality with a tolerance. For an exact price-level
  identity, prefer an integer tick index or an exact scaled quantity.
- Reject callables, iterators, views and other types lacking suitable
  equality. A hash collision must still compare the complete key.

Iteration follows logical insertion order even after table growth,
parallel preparation or checkpoint restore. Replacing a value keeps its
key's position. Repeated set insertion leaves the order unchanged.
Removal followed by insertion appends a new entry. Preserve source order
when merging parallel work and require a defined order for observable
construction. Never expose hash-table layout or worker completion order.
Test inserting A, B, A, then removing and reinserting A. Expect A, B
before removal and B, A afterwards.

Implement SIMD paths for eligible bulk hashing, comparisons and probes
with a portable scalar path. Measure key widths, column layouts, tails,
alignment, nullable masks, collisions and small inputs. Check both paths
against the same reference for equality, order, errors and replay across
worker counts. Account for the memory cost of retaining insertion order.
Use [P09](performance.md#p09-require-evidence-for-performance-sensitive-changes)
before making performance claims.

## Structural dataset types

Use `dataset<T>` to describe an observation schema by its payload type
`T`. A named schema and an inferred projection can both satisfy it.
The `view` type form supplies access to eligible observations. A schema
alone grants no access and never converts an ordinary sequence into a
source of observations.

| Form | What the signature requires |
| --- | --- |
| `view Quotes<SEK, North>` | The declared schema with those specific arguments |
| `view dataset<Price<SEK, North>>` | Any authorised view with that price payload and the capabilities required by its uses |
| `D: dataset<T>` with `view D` | Bind the concrete schema to `D` and its payload to `T`. Repeated uses of `D` must agree |

Use the following fragment in the M10.6a grammar draft. Add `view-type`
to the value type alternatives and `dataset-type` to generic parameter
bounds. A path in the subject position resolves to a named schema or a
schema parameter.

```ebnf
dataset-type   = "dataset" "<" type ">" ;
view-type      = "view" ( dataset-type | path [ type-args ] ) ;
```

Match the payload using ordinary type identity, including units, nominal
arguments and nullability. Different schemas can independently satisfy
`dataset<T>` without becoming interchangeable as a named schema. Retain
the concrete schema through specialisation. Two uses of `view dataset<T>`
share the payload constraint alone. Use one `D` when the schema must also
match. Schema equality never implies the same source, observer or cutoff.

```millrace
func recent<T, D: dataset<T>>(
    pos observations: view D,
    pos start: Instant,
    pos end: Instant,
) -> view D
    = observations.window(start = start, end = end);

func latest<T, D: dataset<T>>(
    pos observations: view D,
) -> T?
    = observations.last();
```

Filtering and windowing retain the schema. A one-to-one `map` can change
the payload and infer a derived schema. Do not require a declaration for
each intermediate result. Carry keys, time roles, ordering evidence,
provenance and access restrictions in the semantic representation through
function boundaries. Keep the concrete observer and cutoff with the
authorised view, outside the generic type arguments.

Check operations after substitution. A time window requires an applicable
time role. `last` requires a defined order. `asof` requires an event-time
selection with unambiguous resolution. Diagnose a missing structural
requirement at the application and the operation that requires it.
Check data-dependent violations such as unresolved ties before using the
result. Never substitute physical file order.

### A projected quote

Use the [quote schema](#schemas-and-sources) with required bid and ask
prices for one instrument.

```millrace
func midpoint(pos item: Quote<SEK, North>) -> Price<SEK, North>
    = (item.bid + item.ask) / 2;

func price_at(
    pos prices: view dataset<Price<SEK, North>>,
    pos cutoff: Instant,
) -> Price<SEK, North>?
    = prices.asof(cutoff);

func midpoint_prices(
    pos quotes: view Quotes<SEK, North>,
) -> view dataset<Price<SEK, North>>
    = quotes.map(midpoint);

func midpoint_at(
    pos quotes: view Quotes<SEK, North>,
    pos cutoff: Instant,
) -> Price<SEK, North>?
    = price_at(midpoint_prices(quotes), cutoff);
```

The same `price_at` accepts a compatible named price feed. Reject passing
the unprojected quotes, prices for another instrument, or a sequence of
prices without observation metadata. Here `map` changes the payload while
retaining each observation's logical key, event time, revision, effective
visibility and order. The derived value records the transformation and
source revision. It cannot
expose `bid` or `ask` as fields of the price. A projection that depends on
additional observations must also respect their availability and permissions.

Consider two versions of one quote. Times are milliseconds after opening.
Assume immediate authorised delivery at the listed availability time.

| Key | Event | Available | Revision | Bid | Ask | Midpoint |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 42 | 10 | 12 | 1 | 99 | 101 | 100 |
| 42 | 10 | 20 | 2 | 99 | 103 | 101 |

Hold the event cutoff at 10 ms and evaluate the same expression against
three separately authorised views. At 11 ms expect `none`. At 15 ms
expect 100. At 21 ms expect 101. Replaying the 15 ms decision must still
produce 100. The query cannot advance the observer's knowledge by moving
the event cutoff. An ordinary sequence of prices loses this distinction.

Keep the projection lazy. A plan can share temporal indexes and compute a
midpoint on demand. A second table and a copy of every timestamp are
unnecessary. A many-to-one aggregate or a join needs its own rules for
the resulting keys, times and order.

## Evaluation boundaries

The declared fit or scoring procedure identifies the protected result.
A snapshot, role and selection alone cannot identify a claim. Bind the
frozen parameter values, permitted inputs, selection policy, cutoff and
scoring targets together. Keep the validation path separate from final
holdout scoring. A positive gap ends the eligible economic window earlier.
It never makes an unpublished label known. At the same tick, delivery
batch and the declared information boundary decide eligibility.
See [walk-forward validation](../language/empirical.md#walk-forward-validation)
for the endpoint rules and repeated folds.

## Combined observations

Preserve the two keys and both stamps through an indexed join. The left
input establishes traversal order. Require a unique right key, including
an absent key, after visible revision selection. Reject ambiguity before
exposing a partial index. Keep groups in first-key order, folding each
stream in source order. The [standard library](../language/empirical.md#grouping-and-indexed-joins)
returns ordinary iterators and immutable collections.

A joined or aggregated result cannot inherit an arbitrary member's
timestamp, revision or permissions. Its earliest availability includes
all contributing deliveries and the evidence establishing membership,
including negative reads and closure of a window. An aggregate available
as of one cutoff cannot be replayed as of an earlier cutoff merely by
changing its label. Require explicit roles and a revision policy when
publishing a combined result as a new physical dataset. Retain original
lineage in any protected use.
