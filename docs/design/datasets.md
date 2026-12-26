# Result datasets v1

A report answers the immediate question. A dataset contains the detailed
analytical relations. A checkpoint resumes execution. The existing JSON
and JSON Lines protocols retain their own version and semantics. Neither
verbosity nor locale changes data selection. No implicit file creation.

## Delivery sequence

1. **M10.5a2.1 shipped.** Schema, selection and writer interface.
2. **M10.5a2.2 shipped.** Project committed simulation facts independently of trace retention.
3. **M10.5a2.3** Publish Parquet by default or CSV on request. Check independent Python readers.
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
