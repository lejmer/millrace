# Simulation host v1

[Architecture](architecture.md#ar07-headless-operation-and-external-clients) ·
[Command definitions](../../crates/millrace-protocol/src/host.rs) ·
[Python client](../../clients/python/millrace.py) · [Verification](../implementation.md#m10-implementation-log)

## Run a study

Build the release CLI from the repository root. The client uses Python 3
and the standard library. The graphical editor additionally uses Tk.

```sh
cargo build --locked --release -p millrace-cli
python clients/python/millrace.py docs/language/examples/rebalancing.mr --host target/release/millrace --study LotSizeEffect --export target/study.json
python clients/python/studio.py
```

For a direct CLI comparison use
`millrace compare left.mr right.mr LotSizeEffect --export report.json`.
Both files must be standalone entry modules. Omit `--export` to read the
comparison on stdout. The Rust CLI protects existing export files.
The [Rust client](../../crates/millrace-protocol/src/host/client.rs) accepts
a buffered response reader and a command writer. Call `Client::connect`
once then `call` with typed commands. The CLI uses the same encoder against
an embedded host.

For the Python CLI, omit `--study` to inspect declarations. Supply `--manifest examples/markets/fund.json --through 12`
to simulate and `--compare other.mr` for the same inputs against another
revision. The CLI writes JSON to stdout unless given an export path.
The export contains research data. Choose a private destination.

To see why a trade changes, select **Run & compare** in the editor.
Move to record 8 and choose **Explain selected record**. In the declaration
tree select **RebalancingFund → definition buy_lots**. Change
`if venue_open` to `if !venue_open`, apply the declaration and run again.
The first difference is the proposal at record 7, two shares versus zero.
The timeline follows the new run. The first run remains the baseline.
Group by role to follow `buy_lots` to its dependencies. Choose a study by
name and use **Study** to inspect its outcomes. **Generate source** opens
an editable standalone study. Building it creates a source revision without
the earlier dynamic manifest. **Export result** writes the displayed JSON.

This Python example runs from the workspace root.

```python
import json
import sys
from pathlib import Path
sys.path.insert(0, "clients/python")
from millrace import Connection

fund = Path("docs/language/examples/rebalancing.mr")
job = json.loads(Path("examples/markets/fund.json").read_bytes())
with Connection("target/release/millrace") as owner:
    model = owner.build({fund: fund.read_text(encoding="utf-8")}, job)
    run = owner.start(model["revision"])
    reader = owner.grant(run.target, actor=0)
    view = reader.watch(run.target)
    run.control("step", unit="batch", through=12)
    print(reader.watch(run.target, view)["state"]["accounts"])
    other = run.branch(run.checkpoint()["checkpoint"])
    run.advance(12)
    other.advance(12, quantum=2)
    assert run.compare(other)["first"] is None
    print(run.explain(8)["activation"])
    owner.call("revoke", session=reader.id)
```

To inspect newly generated hypotheses in the same editor, use the
research job directly. The host checks the emitted source as a new
revision. For source-only studies use `--source` without a manifest.

```sh
python clients/python/studio.py --source examples/research/credit.mr --research examples/research/credit.json
```

## Transport and trust boundary

`millrace host [--store PATH] [--lag N] [--audit-bytes N]` serves one
trusted parent over private stdin/stdout pipes. There is no network listener.
Each frame is one UTF-8 JSON object followed by LF. Send one request and
consume its reply before sending another. The first line is an owner grant
with `v`, `session`, `key`, `actor` and `target`. Copy only the first three
fields into requests. Never log the handshake or envelopes. The following
illustrates a request with a placeholder key and its response.

```json
{"v":1,"session":1,"key":"<secret>","command":{"op":"list"}}
{"v":1,"ok":{"head":0,"runs":[],"checkpoints":[],"audit":0}}
```

A failure has `v` and `error` instead, with a machine-readable `code` and
optional diagnostics. Unknown versions fail with `version`. Malformed
envelopes and commands fail with `request` or `command`. Readers may ignore
additive response fields. Incompatible changes require a new version.
Use lossless integers, including for delivery IDs above 2⁶³ and exact
rational numerators. Positions use zero-based lines and UTF-16 code units.
Byte ranges use UTF-8 and exclude the end. Economic time is an integer
tick plus a batch. All offsets are zero-based.

The parent may broker many sessions. It owns the pipe, the journal and
all capabilities on it. Do not share that pipe, a Python process with
untrusted code, or a store path with a participant. Relay only the
participant's own requests and replies through a trusted broker.
The host checks a fresh 256-bit bearer secret against the session's
stored digest before decoding its command. A session number alone conveys
no authority. A `target` always contains both `revision` and `run`.

| Owner command | Effect |
| --- | --- |
| `list` | Read current source head, runs, saved IDs with origins and audit length |
| `grant(target, actor)` | An actor index creates participant access. Explicit null creates read-only research access to this run and revision |
| `revoke(session)` | Invalidate a delegated grant and its cursor immediately |
| `audit(offset)` | Read one accepted command with its ordinal and total count |

Participants may use only `snapshot`, `changes` and `inbox` on their target.
They see clock, identity, their accounts, incoming port descriptions and
archived inbox counts. Inbox contents require an archived recipient route.
They receive no global record counts, checkpoint bytes, market book,
source graph or research evidence. Researchers may also read that target's
trace, columns and explanations, and inspect, navigate, study or generate
from the pinned revision. Every other operation requires the owner.
Revocation takes effect before the next request. Previously disclosed
data cannot be recalled.

## Building and inspecting

| Command | Result |
| --- | --- |
| `build(base, files, manifest?)` | Whole workspace of ordered `{uri,text}` documents, entry first. Return revision, module, diagnostics and optional dynamic plan digest |
| `edit(base, element, text)` | Replace one named declaration, including its keyword and terminator, and retain its qualified identity |
| `inspect(revision)` | Source files, declaration hierarchy, named ports and types, premises, dependency edges, diagnostics, optional manifest and lowered actor and route identities |
| `source(revision, file)` | Historical URI, source version and text |
| `locate(revision, file, line, character)` | The exact use and its bound definition |
| `study(revision, name, steps, offset=0)` | Finding, eligible cases, exclusions, evidence, diagnostic outcomes and source site |
| `compare_studies(left, right, name, steps)` | Compare the same named study at two revision numbers. Return both findings, first differing case, evidence and exclusion-count equality |
| `generate(revision, name)` | Editable study source and origin mappings |
| `research(revision, job)` | M8 discovery report including the generated hypothesis source when available |

Use base zero initially and the current head thereafter. A stale base,
invalid model, failed manifest or lost identity publishes no revision.
Use a full build for renames. An element path combines its module, owner
and role/name pairs. File versions may predate the workspace revision
when an edit shares unchanged files. The manifest uses the same Job as
`simulate`, including [network](../../examples/dynamics/network.json) and
[market](../../examples/markets/fund.json) inputs. Rust builders can submit
a serialised Job with a ScenarioIr through the same command. Research
uses the [M8 job](../../examples/research/credit.json). No path in a
document grants file access.

Cases contain named typed inputs and outputs, baseline and optional
treatment. Rationals are integer pairs. Derivations identify inputs,
expressions, rule edges, relations and exact affine bounds. Check
`complete` before using a threshold. Support proofs index the candidate
table. Advance offset by 256 until reaching both `case_count` and
`evidence.count`. Compare cases by declared order. Evidence comparison
includes local proof identities and does not establish semantic equivalence.
Diagnostics distinguish `compile`, `runtime`, `warning` and `open`. Use the
code and source locations for tooling. Runtime failures include the failed
instant and available delivery and route IDs. A command may succeed and
report a runtime failure after earlier committed transitions. Inspect
`diagnostics` before using its results.

The editor server advertises `experimental.millraceHost = 1`.
Request `millrace/openHost` once for an ephemeral owner grant. Pass full
frames as `millrace/host` parameters. Explicitly build the documents to
pin for research. Normal text document changes and closing a file leave
the study snapshots intact.

## Control and evidence

| Command | Effect |
| --- | --- |
| `start(revision)` | Prepare the VM on first use and return a target and initial status |
| `control(target, version, action)` | Admit one action at the current run version, then return updated status |
| `checkpoint(target, version)` | Save an immutable branch point and return its ID, engine image length and SHA-256 digest |
| `branch(target, checkpoint)` | Restore the saved target into a separate paused run at version zero, including any scheduled edit |
| `snapshot(target)` | Get a fresh authorised view and cursor at position zero |
| `changes(target, cursor)` | Get the successor view and any new permitted trace records |
| `inbox(target, route, offset)` | Page delivered messages on one permitted archived route |
| `columns(target, version, offset)` | Read account owner, unit and balance columns plus tagged state cells under one version |
| `trace(target, offset)` | Page committed records, including market events for market outcomes |
| `explain(target, index)` | Resolve a record, route, proposals, source binding and replayed call when present |
| `compare(left, right)` | Compare targets in trace order, with first divergence and final summaries |

An action is a JSON object with `kind` and the following fields.

- `resume` takes inclusive `through` and `quantum` of 1–65,536 engine
  transitions. `continue` takes only `quantum`. Send it while `running`
  contains the horizon. Each request yields at a committed boundary.
  The work limit spans the whole continuation chain.
- `pause` leaves pending work intact and clears the goal. The host never
  advances between requests. A broker can interleave clients between quanta.
- `step` takes `through` and `unit` of `batch` or `time`, following
  [execution semantics](execution.md). Playback is local to the client.
- `intervene` takes a future `after` tick and an atomic `changes` list
  with `Enter`, `Retire`, `Connect` or `Disconnect` keyed by stable ID.
  For example, `[{"Disconnect":30},{"Retire":20}]` retires the receiver
  of the network example. Validate on a private image, drain all batches
  through that tick, then apply once. One pending edit is permitted.

A version mismatch fails with `stale_command`. Re-read the snapshot after
a doubtful delivery. A branch references its exact origin. Source edits
leave existing runs pinned. A new source revision needs a new run.

Each session has one current cursor. Verify `previous` and the consecutive
`position`. Reuse, cross-session and cross-target cursors fail. `idle`
means the authorised projection is unchanged. An actor reads new messages
by route and previous inbox count. Research views include up to 256
balances and state cells, counts for both and an absolute record position.
If more than the configured lag (1–256) has accumulated, `gap` requires
a new snapshot. After a lost reply or invalid cursor also resynchronise.
Read retained history separately in pages of 256. Select full retention
when every decision must remain inspectable.

An explanation replays the accepted lineage on fresh economic state and
checks the trace prefix and selected market record before releasing an
activation. `layout` maps input slices to named boundaries. The catalogue
lists declared premises. `referenced_premises` identifies direct references
from the enclosing declaration and selected outputs. Neither set is a
minimal support proof. The first difference compares retained outcomes.
Final summaries separately compare clocks, sequence, balances, state,
pending count, evidence, changes and trades. Neither comparison substitutes
for an engine checkpoint digest.

## Recovery and capacity

Outcome-changing commands, including builds, checkpoints and forks,
reserve mandatory audit capacity before mutation. The default 64 MiB
budget charges canonical command bytes plus 68 bytes per record. On
`audit_full` reads remain available. Restart with a larger budget for a
durable store. A viewer has no producer queue and cannot consume audit
capacity by polling. The owner must manage the run's own retention policy.

With `--store`, an exclusive file starts with `MRLOG001`. Each record
contains a little-endian u32 length, UTF-8 command, 32-byte result digest
and 32-byte chained SHA-256 checksum. Sync precedes acknowledgement.
Storage failure fences the host. Restart with the same executable and
store to rebuild revisions, actions, checkpoints and runs. A bad record,
torn tail, incompatible replay or larger-than-budget history fails closed.
After restart, obtain fresh grants and snapshots. Consult `list` and
`audit` before retrying an unacknowledged change. Without a file, state
lasts only for the lifetime of the host.

Keep the store private. It contains model inputs and no session keys.
Checksums detect accidental corruption. A trusted storage owner must
prevent replacement, truncation to an older complete prefix and hostile
rewrites. This release offers no cross-version journal migration.

Requests must fit in 8 MiB including the pipe terminator. Oversize or
unterminated pipe frames close the transport. Each build accepts up to
256 documents. A host admits 256 revisions, 16 revisions with executors,
128 runs, 256 live sessions including the owner and 256 saved images
totalling at most 256 MiB. A study admits at most one million derivation
steps. These are admission limits. They do not cap total working memory.
Whole graph inspection, study evaluation, summary comparison and runtime
history still depend on the input. See the [review](../reviews/m10.md).
