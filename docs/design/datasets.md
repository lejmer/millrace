# Result datasets v1

A report answers the immediate question. A dataset contains the detailed
analytical relations. A checkpoint resumes execution. The existing JSON
and JSON Lines protocols retain their own version and semantics. Neither
verbosity nor locale changes data selection. No implicit file creation.

For planned input datasets, see [M10.6](empirical-data.md). Reusing a
result as input requires a schema mapping and a declared information time.

## Delivery sequence

1. **M10.5a2.1 shipped.** Schema, selection and writer interface.
2. **M10.5a2.2 shipped.** Project committed simulation facts independently of trace retention.
3. **M10.5a2.3 shipped.** Publish Parquet by default or CSV on request. Check independent Python readers.
4. **M10.5a2.4 shipped.** Project the other analytical commands through the same contract.
5. **M10.5a2.5 shipped.** Measure, exercise failure recovery and review the architecture.

## Contract

A dataset is an immutable directory. Readers require `manifest.json`.
It carries the format version, Millrace version, language edition,
command, completion status, provenance metadata and table inventory.
Before the first release, evolve schemas in place and keep version 1.
The manifest describes the actual columns in each export.

Every table entry supplies its own schema version, description, total
row count, ordered columns, key and required tables. Single-file tables
carry `file`, `bytes` and `sha256` directly. Larger tables carry an
ordered `parts` array instead. Each part supplies those three fields
and its own `rows`. Read all parts in manifest order. The first file
always has the table name. Subsequent files add a numeric suffix before
the extension. Use the inventory even if only one file is expected.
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
the dataset. Empty tables still have a schema. A new file format implements
`Encoding` and `Writer`. The directory factory opens one writer per
part and computes its receipt. A custom destination can implement
`Factory` directly. A writer may cap batches per file. Once the cap is
reached the next nonempty batch starts a new part. Empty selections
never create a trailing part.

The runtime owns ordering and atomic economic publication. A writer
must never change a decision, draw, clock or visibility boundary.
A reader may only export facts available under its existing authority.
Export of a resumed run must specify coverage and must never manufacture
the missing prefix. A partial interval is never a full observation.
The [series table](series.md) is separate from recorded events. A job
with periodic requests includes it by default. Choose `--tables series`
to write only samples and their unit directory. The key is request ID,
period number and ordinal within that request and close. A member key
identifies a population lane across closes. A histogram ordinal only
orders bins within a close. Preserve nulls, observation witnesses and
the `metadata.series` coverage and definitions when joining runs.

## Simulation projection

The [catalogue](../../crates/millrace-experiments/src/results/schema.rs) defines keys
and dependencies. Account paths identify named resources when available.
Use `actors.actor_id`, `routes.route_id` and `accounts.account_id` within
one pinned plan. The `actors` table includes nullable
`member_key` (unsigned 64-bit). For a population, `name` names the family
and `member_key` identifies its member. A scalar has a null key.
Join `states` and `accounts` to `actors` by `actor_id`. Resource paths
and route names describe templates and may repeat. Join `routes` to
the source and recipient actor IDs to disambiguate them.
An effect key is the committed sequence and its zero-based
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
With a [trade archive](trade-archive.md) the same snapshot writer merges
settled and open rows by original trade ID. Selecting only event tables
skips the history scan. A failed archive read aborts publication.

## Writing a dataset

Follow the [CLI setup](../../examples/README.md#run-the-examples). Use a new
directory for each export. A simulation without `--manifest` opens the
JSON file beside its input with the same stem. Supply the inclusive
horizon explicitly. The source and grants can live separately.

```sh
millrace simulate examples/dynamics/circulation.mr --for 3d -o results
millrace simulate docs/language/examples/turns.mr --manifest examples/dynamics/turns.json --for 3650d -o ten-years
millrace simulate examples/dynamics/funding.mr --through 57720 -o funding --output-format csv
```

`-o` is short for `--output`. The first command writes to `results` under
your current working directory. Find its absolute path under **Dataset**
at the end of the human report. Open `manifest.json` there to see which
tables were written.

Use `--tables payments,final_balances` for
a subset or `--columns payments.amount_minor,payments.accepted` to narrow
a particular table. Other selected tables keep their columns. Use
`--batch-rows` to override the default. With a dataset, the human simulation
report skips the activity preview. Use `-v` for the retained trace.
The manifest controls retention independently. To bound retained trace
memory, use required retention with an empty archive and trace disabled.

Parquet uses Snappy, UINT_64 annotations, delta binary packing for integer
columns and dictionaries for text. Each batch becomes one row group.
Rotate at 256 row groups per file to bound live footer metadata.
At the default row limit a part holds up to 2,097,152 rows. CSV uses one
file per table.
CSV uses a UTF-8 header, comma delimiter, standard quoting, decimal
integers, round-trippable floating point and lowercase booleans. Null
is `\N`. Remove one leading backslash from a string starting with two
after checking for null. Use the manifest types to avoid inferring IDs
as floating point. See the [Python check](../benchmarks/datasets.py).
For example, with DuckDB installed, run the following in Python.

```python
import json
from pathlib import Path
import duckdb

root = Path("results")
manifest = json.loads((root / "manifest.json").read_bytes())
assert manifest["status"] == "completed" and manifest["format"] == "parquet"
table = next(t for t in manifest["tables"] if t["name"] == "payments")
files = [str(root / p["file"]) for p in table.get("parts", [table])]
payments = duckdb.read_parquet(files)
print(payments.filter("accepted").aggregate("from_account, sum(amount_minor)", "from_account"))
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
tables. A support search also records the saved and restored cursor hashes.
Use only the latest closing snapshots and one set of definitions.
JSON retains its existing complete retained-prefix semantics.

## Analytical commands

Add `-o DIR` to any of these workflows. The same selection, format and
batch options apply. Keep the report format independent. For instance
`--format json -o results` still writes Parquet. Source formatting,
packaging, code emission and the private host keep their own protocols.

```sh
millrace check examples/research/credit.mr -o checks
millrace run examples/research/credit.mr Credit funds=5 reserve=1 -o run
millrace eval docs/language/examples/algebra.mr estimate -o fit
millrace inspect examples/research/credit.mr Credit -o plan
millrace study docs/language/examples/rebalancing.mr LotSizeEffect -o trials
millrace research examples/research/credit.mr -o research
millrace compare left.mr right.mr LotSizeEffect -o comparison
millrace compare examples/dynamics/sectors.mr --against examples/dynamics/tight.json --explain -o policy
```

| Command | Tables and interpretation |
| --- | --- |
| check, verify | `files`, `diagnostics`, `related`. Byte ranges exclude the end. Failed checks publish diagnostics with status `failed` and preserve the error exit. |
| run, eval | `bindings`, `values`, `solves`, `residuals`. Includes supplied and defaulted values, selected results and solve evidence even in quiet mode. |
| inspect | `bindings` and default `values`, scalar `steps`, `operands`, `roots` or procedure `routines`. Does not run the model. |
| study | `cases`, `bindings`, `derivation`, `supports`, `removals`, `witnesses`. Each proof is exported during search. Partial searches have status `partial`. Resuming lists new proofs with segment-local IDs. Witness ordinal zero certifies consistency. |
| compare studies | `comparison` and `differences`. Host v1 supplies the first differing case with all available arm values from both sides. Evidence and exclusions can differ independently. |
| compare policies | `interventions` and `effects` with per-metric denominators. `decisions` contains the first explained pair. Substitution adds `accuracy` and `costs`. Divide estimates by 10 raised to `scale`. Accuracy limits are already in display units or percent. Missing values are null. [Interpretation](cli.md#paired-simulation). |
| research | `assumptions`, `references`, `candidates`, `domain`, `scores`, `training`, `holdout`, `excluded`, `blocks`, `looks`. Scores carry disclosure, method, scope, fingerprint and alpha. Each planned look has a cumulative decision count and nullable gain and radius. Unreached looks and reused outcomes have null bounds. The sibling JSON is the default job. With `--assumptions` only the matching rules and references are available. |

For a run, evaluation or inspection, join on `binding_id`. Index
`metadata.types` with that ID for the complete domain, axes and unit
basis. The empty path denotes a top-level value. Nested records and
lists append slash-separated zero-based positions. Coordinates (0, 0)
denote the value itself, including array shape. Array elements use
one-based row and column coordinates in logical order. Numerators and
denominators remain separate integers, including for exact imaginary
parts. Solver residuals and certificate bounds use exact rational text
because their integers can exceed 64 bits. Callable IDs are local to
the evaluation. For studies use the typed input and output definitions
in metadata. Keep `case_id` and `arm` together when joining bindings.
