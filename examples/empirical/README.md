# Point-in-time price replay

The [written experiments](payoff.mr) value the same call at expiry using
two vintages of a [small price feed](data/prices.csv). Run from the
repository root.

```sh
cargo run --locked -p millrace-cli -- study examples/empirical/payoff.mr Initial
cargo run --locked -p millrace-cli -- study examples/empirical/payoff.mr Revised --format json
```

The first release arrives at second 11 with a price of SEK 104.50. At
second 12 the feed corrects the price to SEK 101.00. With a strike of SEK
100, the two intrinsic values are SEK 4.50 and SEK 1.00 per share. Both
experiments select the quote for second 10. Only the knowledge cutoff
changes. JSON reports exact ratios in storage units alongside the scale,
the source fingerprint and the chosen revision.

The `Projected` experiment passes the restricted view into
`observed_close`. It projects each chosen quote through a normal Millrace
function. The output and selected revision should match `Initial`.

```sh
cargo run --locked -p millrace-cli -- study examples/empirical/payoff.mr Projected --format json
```

## Batch-level delivery

The [in-memory test](../../crates/millrace-frontend/tests/observations.rs)
uses the same model with a correction delivered one batch later.

```sh
cargo test --locked -p millrace-frontend --test observations
cargo test --locked -p millrace-data
```

| Decision | Eligible price | Intrinsic value |
| --- | --- | --- |
| Tick 10 | Missing | No activation |
| Tick 12, batch 0 | 104.50 | 4.50 |
| Tick 12, batch 1 | 101.00 | 1.00 |
| Replay tick 12, batch 0 | 104.50 | 4.50 |

The host supplies the dataset and observer policy through Rust. The model
contains neither. The host checks an exact economic key at each decision.
Revising an observation changes its revision number while preserving its
entity, economic tick and sequence. A new trade at the same tick needs a
distinct sequence. A later receipt can delay visibility beyond publication.
An unavailable required quote stops evaluation. A null price also stops
evaluation and has a separate failure.

The in-memory provider takes ordered keys, ascending revisions per key,
and aligned integer, fixed decimal or boolean columns. The caller supplies
an immutable access policy and a digest covering source and policy details.
Changing a projection, its type, any value or the supplied digest invalidates
the snapshot fingerprint. Retain the fingerprint outside the model for
replay. A view can narrow its knowledge boundary and query a different
economic time, including the time of an already announced future event.

## Reading files

The host entry point is `millrace_host::snapshots::Format::open`.
Use a study directory and relative file path. Parquet is the default.
See [the equivalence test](../../crates/millrace-host/tests/snapshots.rs)
for the mapping, precision, revision and null rules.

```sh
cargo test --locked -p millrace-host --test snapshots
```

Every mapping requires event and availability ticks on the same timeline.
Omitted entity, sequence, revision and delivery batch default to zero.
Use explicit keys for multiple events per entity and tick. Times are
nonnegative integer ticks. Convert civil timestamps before ingestion.

The Parquet adapter reads projected flat signed integer, boolean and
integer-backed decimal columns. It accepts a matching decimal scale up to
18 and uses the workspace's Snappy codec support. The UTF-8 CSV adapter
accepts explicit delimiter, quote, null marker and decimal separator.
CSV decimals must fit the declared scale exactly. Both readers reject
duplicate header names. The adapters never treat a null as permission
to fall back to another revision.

The host captures the input bytes in memory, then decodes bounded batches
into an ordered projection. The defaults cap the capture at 64 MiB, the
row count at one million and the projected cells at ten million. Those
are input limits. Decoder memory and the retained projection cost extra.
Use trusted study directories and files. Partition streaming, predicate
pushdown and live providers remain separate work.

## An observation clock in Millrace

[Renko](renko.mr) uses a one-box reversal rule. The input is a small
synthetic tape in economic order. A move of SEK 2 completes one box.
The reference starts at SEK 100 and moves only by whole boxes. A move
from 100 to 107 crosses 102, 104 and 106, leaving one krona unconsumed.
The next two trades at 105 and 101 produce two downward boxes in total.

```sh
cargo run --locked -p millrace-cli -- eval examples/empirical/renko.mr first
cargo run --locked -p millrace-cli -- eval examples/empirical/renko.mr third
cargo run --locked -p millrace-cli -- eval examples/empirical/renko.mr fifth
```

| Output | Trade | Ordinal | Event second | Available second | Close in öre |
| --- | ---: | ---: | ---: | ---: | ---: |
| first | 2 | 0 | 2 | 5 | 10200 |
| third | 2 | 2 | 2 | 5 | 10600 |
| fifth | 4 | 1 | 4 | 7 | 10200 |

The second trade is published before the first. Its boxes depend on a
prefix that includes the first trade, so this reconstruction makes them
available only at second 5. The tape is an already ordered sequence. A
live consumer must also establish that the prefix is complete.

`items` and `scan` retain the current reference across trades with no
emission. A crossing yields one compact run. `unfold` expands only as
many boxes as the consumer requests. The series can serve as observations
without changing how the underlying market evolves or settles.

## Simulate two activity clocks and observe the resulting prices

```sh
cargo run --locked -p millrace-host --example activity
```

[activity.mr](activity.mr) assigns two different operational units to the
positive and negative Lévy components. The standard library checks each
drift, volatility and jump intensity against its own clock. Interchanging
the components fails type checking. Their separate drivers and coupling
policy are specified by the [host example](../../crates/millrace-host/examples/activity.rs).

The negative component runs on a gamma subordinator. When downside
activity first reaches 0.75 the exchange changes the positive rate from
0.5 to 3 for subsequent intervals. The host samples the difference of the
two compensated Lévy components as a log return. Each clock uses 4,096
ticks per operational second with explicit downward quantization. The
physical grid is 16 ticks per second. Prices are rounded to the nearest
öre with ties to even, then [renko.mr](renko.mr) computes completed
two-krona bricks. The simulation never reads the rounded price.

At tick 64 the example saves both the engine checkpoint and the last
completed close. It rebuilds the observation VM before continuing.
The test compares every emitted close and multiplicity with an uninterrupted
run. This is a Janiform-style two-clock control with a single feedback
event and finite jump bins. It omits seasonality, news and the full
self-exciting intensity model.

## Retrospective currency conversion

The [currency example](fx.mr) uses six historical reference rates. The
[fixture and source notes](rates.md) distinguish the actual observations
from our assumptions about their availability.

```sh
millrace study examples/empirical/fx.mr Retrospective
millrace study examples/empirical/fx.mr Retrospective --estimate january.history.rate --bundle rates.mrb --embed-inputs
millrace study rates.mrb Retrospective -o results
```

The last fixing converts EUR 1,000 into SEK 11,211.50. The fit has five
increments over seven days. The three-day interval from Friday to Monday
enters the likelihood once. To check the publication boundary, repeat
the estimate from source with `--as-of 1705017636`. No observation is
available one second before this exercise releases the archive.

## Simulate an asset while replaying two bulletins

```sh
cargo run --locked -p millrace-cli -- study examples/empirical/releases.mr February
cargo run --locked -p millrace-cli -- study examples/empirical/releases.mr March
cargo run --locked -p millrace-host --example releases
```

[PolicyGap](releases.mr) reports the policy rate minus the last
published estimate of January inflation, in basis points. Both
[policy](data/policy.csv) and [inflation](data/indicator.csv) are synthetic.
Their timestamps count elapsed seconds from January 1 of a simulated
non-leap year. The decision dates are midnight at the start of the day.

| Decision | Policy | January inflation known then | Gap |
| --- | ---: | ---: | ---: |
| January 31 | 3.00% | Unpublished | Unavailable |
| February 20 | 3.00% | 2.30% published February 14 | 70 bp |
| March 15 | 3.25% | 2.10% revised March 14 | 115 bp |

The [host example](../../crates/millrace-host/examples/releases.rs)
uses the same declarations, mappings and data. It installs the two
publication streams alongside a simulated asset starting at 100. Its
Gaussian log returns have zero drift and 20% annual volatility on an
elapsed 365-day year. The two bulletins are exogenous, and this control
assumes no price response to announcements. A policy reaction study
would need to model that response. Resume from February and require
identical March results and checkpoint bytes.

To test a mistake, change only the February inflation binding to
`releases.known_at(march_review)`. The contract on the derived spread
must fail during checking. Moving the decision to January 31 instead
fails the required lookup at preparation because no bulletin is public.
