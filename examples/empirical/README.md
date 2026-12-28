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
