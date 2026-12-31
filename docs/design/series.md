# Committed period series

[Run the examples](../../examples/README.md#export-daily-series) · [Written requests](../language/models.md#m12-periodic-recording) · [Costs and checks](../benchmarks/series.md)

A result can describe what was true at a close, what changed during
the interval or what became known then. Each request specifies which.
Adding a reader never schedules an event, changes a solver boundary,
draws a variate or grants an actor a new input.

## Selection

Use `experiment` in the simulation job to select a written experiment
against the job's named economy. Alternatively supply a `series` object
directly. Both paths use [SeriesIr](../../crates/millrace-model-ir/src/series.rs).
The [checker](../../crates/millrace-type-checker/src/series.rs) resolves
kinds, units, ranges and audiences against the selected execution layout.
For example, the following job fragment assumes ticks of one second.

```json
{
  "series": {
    "period": 86400,
    "arm": "baseline",
    "requests": [
      {"name": "spending", "source": {"Paid": 0}, "audience": "Research"},
      {"name": "cash", "source": {"Distribution": {"first": 0, "count": 2}}},
      {"name": "report", "source": {"Observation": {"route": 3, "field": 0}}}
    ]
  }
}
```

Choose one period in ticks from 1 through 2^63 − 1. The arm is a label,
never an instruction to intervene. Names are unique within a nonempty
request list. Names and arm labels are nonblank, at most 128 UTF-8 bytes
and contain no control characters. An optional `expected` kind must agree
exactly. Account handles cannot be exported as observations or state.
Numeric slots are zero-based and pinned to the job's physical layout.
A range includes `first` and contains `count` consecutive slots. Require
a nonempty range with one currency. No implicit conversions apply.

| Source | Interpretation |
| --- | --- |
| `Balance`, `State` | Posted cash by account, or committed value by state slot |
| `Principal`, `Supply`, `Position` | Outstanding debt by lending desk, outstanding units by instrument, units by position |
| `Sold`, `Volume` | Cumulative quantity sold by workshop or traded by book |
| `Sales`, `Traded` | Corresponding interval difference from the previous close or opening register |
| `Paid`, `Received`, `Refusals` | Accepted transfers out of or into an account, or count of refused outgoing transfers. Only direct payment records contribute. Institutional settlements have their own accounting. |
| `Deliveries` | Count of committed deliveries on a route, including revisions |
| `Observation { route, field }` | Latest disclosure in this interval, using delivery time and route precedence |
| `Members { first, count }` | One row per account with physical actor and any stable member key |
| `StateMembers { template }` | All physical lanes of one population state template in lane order |
| `Distribution { first, count }` | Exact frequencies of posted balances across accounts, ascending by value |
| `ActiveDistribution { first, count }` | Same frequencies across mandates active at close, including entrants and excluding departures. An empty cross-section emits one null with frequency zero. |

## Time and evidence

Period k begins at origin + k × period and ends one tick before the next
period. Include every batch at the closing tick. A prefix advancing to t
certifies discrete values strictly before t. A complete horizon also
certifies its final tick. A batch cut alone leaves its tick open. Idle
periods carry stocks, have zero flow and have no fresh disclosure.
Checked integer sums and differences fail on overflow.

The latest valid publication wins. A tie in time, batch and precedence
at the latest valid disclosure fails with an ordering error. Never break
that tie by delivery ID. A validity of n ticks expires at visible tick + n.
An expired unique release retains its witness and a null reading.
Absence has no witness. Each witness identifies delivery, occurrence,
revision, occurrence tick, visible tick and batch, and optional precedence.
A late correction belongs to its delivery interval. Earlier rows never
change. An observation is a research projection. It does not replace the
runtime's checks on actual actor reads.

The [dataset](datasets.md) binds rows to the plan, source and manifest
digests, scenario revision, realisation, arm, request definitions,
inferred kinds and written use sites. The contract map links installed
kernels to binding, declaration, handler and clause spans. Activation
counts cover committed calls over the observed run, including incomplete
periods. They establish handler use. They cannot establish that every
conditional clause fired or that a premise caused a particular value.
Use the separate trace and explanation tools for individual decisions.
The [host](host.md#read-period-series) enforces the request audience
before replay. Local CLI files are owner exports.

## Streaming and restart

Bind [Plan](../../crates/millrace-experiments/src/series.rs) once.
Create a stream at the opening cut, reuse one `Commit` with deliveries
enabled if `Plan::envelopes()` and feed every successful `step_into`
to `observe`. Call `observe_edit` after a successful topology edit.
Call `finish` at a quiescent end. A failed sink invalidates the stream.
Discard its unpublished output. Economic commits remain valid.

Coverage is the half-open period range [first, next). The exclusive tick
frontier `covered_until` can include a partial suffix. Never turn that
suffix into a full observation. A CLI save appends the series identity,
coverage, accumulators and call counts to the economic image and binds
them to its seal. Restore with the same requests. Scratch and lookup
tables are derived. Publication resumes at the first unpublished period,
even across a mid-period checkpoint. A bare economic image lacks these
accumulators. Skip the interval containing its cut and start at the next
opening. A checkpoint never substitutes for the preceding dataset.

Only discrete committed values are supported. Continuous paths need a
declared shared numerical boundary or a validated dense evaluator.
There is no interpolation, automatic aggregation of sampled stocks,
arbitrary expression evaluation or mixed cadence in one experiment.
