# M10.6a · Data, visibility and queries

[Decision record](empirical-language.md) · [Time and clocks](empirical-time.md) ·
[Provider and replay requirements](empirical-data.md#typed-snapshots-and-bindings)

**Design for implementation.** The examples describe prospective Millrace
source. See [views and query composition](#views-and-query-composition)
for the agreed syntax and [open questions](#open-design-questions) for
the remaining choices.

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

Enforce the following distinctions through dependency analysis, including
user functions, fitted parameters, cached transformations and joins.

| Context | Permitted evidence |
| --- | --- |
| Causal | Information available to this decision and observer |
| Retrospective | Reconstruction under an explicitly chosen knowledge cutoff |
| Evaluation | Outcomes observed after the predictions or decisions being assessed |

Do not allow a later outcome to flow back into its own prediction,
calibration or model selection. Separate training, calibration, validation
and final holdout evidence. Trace derived data and the observations that
determined membership. Report retrospective reconstructions separately.
See [research samples](empirical-data.md#research-samples) for acceptance
checks. The syntax for introducing and propagating contexts remains open.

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

Here the bid field is required. The lookup can be absent. Use uniform
function call syntax for composition. The following spellings denote
the same calls in the same order.

```millrace
let average = recent.filter(valid_quote).map(midpoint).mean();
let equivalent = mean(map(filter(recent, valid_quote), midpoint));
```

Keep ordinary calls available. No pipeline operator is needed. Evaluate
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

For example, reject a reference to an enclosing function's `max_spread`
inside this lambda. Tests must also reject reading a hidden clock or model
input. Bray gives an omitted result the meaning of its `unit` value type.
Keep result types explicit in examples. Millrace already uses `unit` for
dimensional units and has no agreed equivalent result rule.

## Open design questions

1. **Iteration and collections.** Millrace already traverses sequences,
   homogeneous vectors and integer ranges under [F2](../language/functions.md#f2-procedural-bodies).
   Decide how ordered views and user-defined sources participate without
   [Bray's iteration traits](https://github.com/lejmer/bray/blob/develop/docs/language/expressions/iteration-source-resolution.md).
   Specify order, bounded work, termination, repeatability and storage.
   Consider the role of maps, sets and groups separately.
2. **Derived views.** A projection such as `quotes.map(midpoint)` has
   no named price schema. Compare `view D` with `D: dataset<T>` and
   `view dataset<T>`. Preserve information restrictions. Specify which
   keys, ordering and temporal roles survive a projection or join.
3. **Calls.** Resolve field and module name collisions, positional
   receiver eligibility, lambda result annotations and explicit context
   parameters for callbacks without captures.
4. **Information contexts.** Specify how the author requests a causal
   view, retrospective cutoff or evaluation access and how the checker
   reports a forbidden dependency path. Include rules for same-tick
   ordering, window endpoints, revised keys and recursive transformations.

**Proposal to test.** A library adapter such as `unfold(initial, next)`
could turn explicit state and a pure step function into a lazy source.
Each step returns `Step<S, T>?` containing an item and successor state.
Only the outer `none` ends iteration, so a present step can carry an
absent item. Test early exit, exhaustion, a nonterminating step sequence,
two independent traversals and a nullable element. Compare against a
direct loop for allocations and work. A custom type would need an explicit
adapter instead of gaining iteration through method-name lookup.

For derived schemas, test whether the same function can accept both
a named feed and a projection. This candidate requires an additional
generic parameter kind and inference for anonymous schemas.

```millrace
func latest<T, D: dataset<T>>(
    pos observations: view D,
) -> T?
    = observations.last();
```

Define what establishes the order required by `last` in both cases.

Then return to [bindings and clocks](empirical-time.md#observation-and-evolution-clocks)
and the remaining [design sequence](empirical-language.md#design-sequence).
Discuss estimation, calibration and validation before implementing them.
