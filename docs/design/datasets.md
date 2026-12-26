# Result datasets v1

A report answers the immediate question. A dataset contains the detailed
analytical relations. A checkpoint resumes execution. The existing JSON
and JSON Lines protocols retain their own version and semantics. Neither
verbosity nor locale changes data selection. No implicit file creation.

## Delivery sequence

1. **M10.5a2.1 shipped.** Schema, selection and writer interface.
2. **M10.5a2.2 shipped.** Project committed simulation facts independently of trace retention.
3. **M10.5a2.3 shipped.** Publish Parquet by default or CSV on request. Check independent Python readers.
4. **M10.5a2.4** Project the other analytical commands through the same contract.
5. **M10.5a2.5** Measure, exercise failure recovery and review the architecture.

## Contract

A dataset is an immutable directory. Readers require `manifest.json`.
It carries the format version, Millrace version, language edition,
command, completion status, provenance metadata and table inventory.
Every table entry supplies its own schema version, description, file,
byte count, SHA-256, row count, ordered columns, key and required tables.
Names are lowercase ASCII identifiers. Keys are local to the dataset.
When combining runs keep their identities separate. Use semantic names
to align definitions between changed plans. A row is one fact at the
declared grain. Empty and unselected tables are distinguishable.

Store booleans, signed and unsigned 64-bit integers, finite binary64
and UTF-8. Never round identifiers through a double. Null means absent,
distinct from zero, false or empty text. Preserve money and prices in
integer storage units with their unit identity. Preserve rational pairs,
complex components and indexed collection elements. Preserve occurrence
and availability times where the producer distinguishes them. Use
ticks and batches, with tick frequency in the metadata. Distinguish
rejected requests from missing records and failed execution.

## Ownership and defaults

`millrace-results` defines logical schemas and reusable typed batches.
`millrace-export` resolves table dependencies and selected columns before
opening encoders. Use all applicable tables and columns by default.
An explicit column projection retains table keys. Unknown names fail.
Flush at 8,192 rows or approximately 2 MiB of logical cells per active
table, whichever comes first. A large individual row may cross that
threshold. Writers consume borrowed dense values and validity levels
synchronously. Backpressure blocks the producer. A failed write poisons
the dataset. Empty tables still have a schema. A new format implements
`Factory` and `Writer` and supplies file receipts at finalization.

The runtime owns ordering and atomic economic publication. A writer
must never change a decision, draw, clock or visibility boundary.
A reader may only export facts available under its existing authority.
Export of a resumed run must specify coverage and must never manufacture
the missing prefix. A partial interval is never a full observation.
The proposed sampled series in M10.5e are separate from recorded events.

## Simulation projection

The [catalogue](../../crates/millrace/src/results/schema.rs) defines keys
and dependencies. Account paths identify named resources when available.
Use `actors.actor_id`, `routes.route_id` and `accounts.account_id` within
one pinned plan. An effect key is the committed sequence and its zero-based
ordinal in that transition. The same delivery can have several effects.
Join a delivery's `occurred_tick` to its availability `tick` and `batch`
without assuming immediate observation. Payload indexes are zero-based.
For typed value columns use `kind` to interpret the integer (including
minor units, account slots or a rational numerator), denominator, real,
Boolean, unit and asset. Observations contain only records and publications
requested by the model. No implicit state sampling takes place.

In Rust, allocate one `Commit` with `results::capture`, then use
`Run::new_with_commit` and `Run::step_into`. Call `results::committed` after
initialization and each successful step. Use `results::snapshot` at the
final cut. Scratch lives outside the checkpoint and scales with one
transition. Envelope payloads are copied only for selected deliveries.
Ordinary execution skips the capture. The run's own retention policy
and ledger lifetimes still apply. The snapshot includes all trades
through the cut, including earlier unsettled trades after a restore.

## Writing a dataset

Build with `cargo build --locked --release -p millrace-cli`. Use a new
directory for each export. A simulation without `--manifest` opens the
JSON file beside its input with the same stem. Supply the inclusive
horizon explicitly. The source and grants can live separately.

```sh
millrace simulate examples/dynamics/circulation.mr --through 259199 -o results
millrace simulate docs/language/examples/turns.mr --manifest examples/dynamics/turns.json --through 315359999 -o ten-years
millrace simulate examples/dynamics/funding.mr --through 57720 -o funding --output-format csv
```

`-o` is short for `--output`. Use `--tables payments,final_balances` for
a subset or `--columns payments.amount_minor,payments.accepted` to narrow
a particular table. Other selected tables keep their columns. Use
`--batch-rows` to override the default. With a dataset, the human simulation
report skips the activity preview. Use `-v` for the retained trace.
The manifest controls retention independently. To bound retained trace
memory, use required retention with an empty archive and trace disabled.

Parquet uses Snappy, UINT_64 annotations and one row group per batch.
CSV uses a UTF-8 header, comma delimiter, standard quoting, decimal
integers, round-trippable floating point and lowercase booleans. Null
is `\N`. Remove one leading backslash from a string starting with two
after checking for null. Use the manifest types to avoid inferring IDs
as floating point. See the [Python check](../benchmarks/datasets.py).
For example, with DuckDB installed, run the following in Python.

```python
import duckdb

payments = duckdb.read_parquet("results/payments.parquet")
print(payments.aggregate("from_account, sum(amount_minor)", "from_account"))
```

The writer stages files beside the target, syncs them, reserves the
directory exclusively and publishes the manifest last. Ignore directories
without that marker. A crash can leave staging files or an incomplete
directory. Start a fresh output in that case. Existing paths are never
overwritten. A checkpoint and a dataset are independent publications.
A failure to publish either returns an error.

A paused segment includes the stopping batch. A resumed segment starts
strictly after its checkpoint sequence. Check the plan digest and match
`checkpoint_sha256` to `resumed_from_sha256` before concatenating event
tables. Use only the latest closing snapshots and one set of definitions.
JSON retains its existing complete retained-prefix semantics.
