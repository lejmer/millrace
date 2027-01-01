# Simulation host v1

[Architecture](architecture.md#ar07-headless-operation-and-external-clients) ·
[Command definitions](../../crates/millrace-protocol/src/host.rs) ·
[Python client](../../clients/python/millrace.py) · [Verification](../contributing/implementation.md#m10-implementation-log)

## Run a study

Put `millrace` on `PATH` using the [CLI setup](../../examples/README.md#run-the-examples).
Run these commands from the repository root. The Python 3 client uses
the standard library. The graphical editor also needs Tk.

```sh
python clients/python/millrace.py docs/language/examples/rebalancing.mr --host millrace --study LotSizeEffect --export study.json
python clients/python/studio.py --host millrace
```

For a direct CLI comparison use
`millrace compare left.mr right.mr LotSizeEffect --export report.json`.
Both files must be standalone entry modules. Omit `--export` for the terminal report or use
`--format json` for the comparison document on stdout. The Rust CLI protects existing export files.
The [Rust client](../../crates/millrace-protocol/src/host/client.rs) accepts
a buffered response reader and a command writer. Call `Client::connect`
once then `call` with typed commands. The CLI uses the same encoder against
an embedded host.

For the Python CLI, omit `--study` to inspect declarations. Supply `--manifest examples/markets/fund.json --through 12`
to simulate and `--compare other.mr` for the same inputs against another
revision. The CLI writes JSON to stdout unless given an export path.
The export contains research data. Choose a private destination.

## Study editor

Use `python -B clients/python/studio.py --host millrace --locale sv` for Swedish controls,
study findings and evidence labels. The default is English. Studio requests
`host --client-labels` to receive the static Fluent labels once in the
owner greeting. Other clients keep the original greeting. Wire keys, source
text and exact values stay unchanged. Some editor messages, system errors
and implementation names remain in English. Use the same checkout for the
Python client and host. Inspection exposes unit names and decimal scales
from the prepared simulation. Amounts without a resolved scale or currency
(such as a raw order limit) display their storage-unit basis explicitly.

Start with `python -B clients/python/studio.py --host millrace --study LotSizeEffect`.
The [walkthrough](../../examples/README.md#inspect-a-run-and-edit-the-model)
uses the fund and its simulation manifest. Passing `--source FILE` alone
opens a standalone module. Add `--manifest JOB --through TICK` for a run
or `--compare REVISED` to open a second file against the original.
With an explicit source and `--through`, both Python clients default to
the adjacent JSON job as in `millrace simulate`. For a study without a
simulation, omit both `--through` and `--manifest`.

Only the bundled demonstration defaults to tick 12. When you supply a
manifest without a stopping tick, Studio uses the prepared plan’s
`first_period_end` (inclusive). If the job has no observation grid, supply
`--through`. Studio checks the range before starting a run. The welcome
view shows the selected interval, clock rate and whether a trace is available.
Simulations may end within a period. Paired policy comparisons require
whole periods.

- **Observation plan** reads the selected study's logical inputs without
  opening providers. The host request `study_plan` takes `revision`,
  `name` and a zero-based `offset` and returns up to 256 rows plus
  `total`. The Evidence tab shows the full mapping and types. Follow a
  location to the declaration. The same read is available through
  `millrace/host` with a research grant for the requested revision.
- **Run study** evaluates the selected experiment, query or hypothesis.
  When a binding reads a dataset, select the file for each named source.
  Cancelling selection preserves the current result. The application
  retains the selected bytes for paging and export of this result. A new
  evaluation asks for a fresh selection. Try the three experiments in
  [payoff.mr](../../examples/empirical/payoff.mr) with
  [prices.csv](../../examples/empirical/data/prices.csv).
  **Report** shows the finding. **Evidence** includes conditions, qualified
  units, premises and witnesses where available. **JSON** previews the
  active page. Diagnostic locations link to the matching source version.
- **Apply edit** asks the host to build a new revision. Unapplied changes
  must be applied or reverted before switching declarations or running.
  A rejected edit leaves the previous revision and the draft available.
- **Compare study** works without running a simulation. The first revision
  is the baseline. **Set baseline** pins the current revision for subsequent
  study and run comparisons. A study can itself have a baseline and treatment.
  A comparison matches cases by position, using one-based case numbers on
  screen and zero-based indices in JSON.
- **Simulate** uses the host's immutable plan. If necessary it runs the
  baseline first. The timeline moves to the first differing retained record.
  **Explain record** requests host replay at that index. Record numbers are
  zero-based throughout. The Python command line supports `--explain INDEX`
  with `--through` for the same operation.
- **Save source** reads the active entry file from the host. **Generate
  source** extracts an editable standalone study. Building that text starts
  a new baseline without a simulation manifest. **Export result** writes
  the active result as JSON. Choose new paths for all file writes.

The Python clients and Rust CLI allow derivations to finish by default. An explicit
`--steps` can leave a proof open. The host retains its steps and the CLI and
editor agree on the finding. Source annotations do not enter proof equality.
The first study page carries the question, conditions, signature and premise
context. Later pages share that context. The Python `study` helper collects
all pages for callers who need them. Studio uses `study_page` and streams
the full result to a staged file with `export_study` on explicit export.

## Python client

This Python example runs from the workspace root.

```python
import json
import sys
from pathlib import Path
sys.path.insert(0, "clients/python")
from millrace import Connection

fund = Path("docs/language/examples/rebalancing.mr")
job = json.loads(Path("examples/markets/fund.json").read_bytes())
with Connection() as owner:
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
python clients/python/studio.py --host millrace --source examples/research/credit.mr --research examples/research/credit.json
```

## Transport and trust boundary

`millrace host [--store PATH] [--lag N] [--audit-bytes N] [--memory-bytes N]` serves one
trusted parent over private stdin/stdout pipes. There is no network listener.
Each frame is one UTF-8 JSON object followed by LF. Send one request and
consume its reply before sending another. The first line is an owner grant
with `v`, `session`, `key`, `actor` and `target`. Copy only the first three
fields into requests. Never log the handshake or envelopes. The following
illustrates a request with a placeholder key and its response.

```json
{"v":1,"session":1,"key":"<secret>","command":{"op":"list"}}
{"v":1,"ok":{"head":0,"runs":[],"checkpoints":[],"audit":0,"memory":{"reserved":0,"limit":1073741824}}}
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
| `recovery_stats` | Read the number of controls covered by verified images during this restart |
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

For a fixed population, `inspect` returns the shared template graph.
Actor and link nodes include `slots` with an inclusive `start` and
exclusive `end` in the physical actor or route directory. Actor nodes
also identify populations with `population`. A grant selects a physical
actor slot. Its snapshot includes the indexed display name and decimal
`member_key` for a member, or a null key for a scalar. The actor sees
only its own accounts and incoming routes.

| Command | Result |
| --- | --- |
| `build(base, files, manifest?)` | Whole workspace of ordered `{uri,text}` documents, entry first. Return revision, module, diagnostics and optional dynamic plan digest |
| `refactor(base, files, moves, manifest?)` | Compile replacement documents with explicit old-to-new element paths and preserve their identities |
| `edit(base, element, text)` | Replace one named declaration, including its keyword and terminator, and retain its qualified identity |
| `inspect(revision)` | Source files, declaration hierarchy, named ports and types, premises, dependency edges, diagnostics, optional manifest and lowered actor and route identities |
| `source(revision, file)` | Historical URI, source version and text |
| `locate(revision, file, line, character)` | The exact use and its bound definition |
| `study(revision, name, steps, offset=0)` | Revision, step budget, finding, eligible cases, exclusions, evidence, diagnostic outcomes and source site. First page includes study context |
| `study_inputs(revision, name, steps, inputs, offset=0)` | Owner-only evaluation with explicitly supplied observation bytes. First page adds snapshot identities, knowledge ticks and read counts |
| `compare_studies(left, right, name, steps)` | Compare the same named study at two revision numbers. Return both findings, first differing case, evidence and exclusion-count equality |
| `generate(revision, name)` | Editable study source and origin mappings |
| `research(revision, job)` | M8 discovery report including the generated hypothesis source when available |

Use base zero initially and the current head thereafter. A stale base,
invalid model, failed manifest or lost identity publishes no revision.
An element path combines its module, owner and role/name pairs. Use the
current `id` for navigation and edits. The separate `identity` field
tracks continuity across edits and explicit moves. For example, pass
`{"alpha/constant/x":"beta/constant/y"}` as `moves` with the new files.
Both endpoints must exist, be unique and have the same declaration role.
Unmapped children follow a moved parent when their local paths still
match. Explicit child mappings take precedence. Ambiguous paths and
collisions fail the whole command. A new `build` starts path identities
afresh. Continuity records author intent and does not imply equivalence.
File versions may predate the workspace revision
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

The editor queues host work on its bounded worker. Use
`$/cancelRequest` with the request ID. The private pipe supports one
exception to the request/reply sequence. Supply a fresh secret of 64
hexadecimal characters in the optional envelope field `cancel_key`.
While awaiting a read, send a line containing only
`{"cancel":"<same secret>"}`. This notification has no reply.
Cancellation is cooperative. Studies check the evaluation token, run
comparisons check between pages and replay checks between transitions.
A computation already inside a single kernel or image validation can
finish before cancellation takes effect. Read clients must handle either
a completed response or `cancelled`. Admitted, audited commands retain
their ordinary publication and acknowledgement rules.

The Tk editor serialises requests on one background worker. **Cancel read**
stops playback and discards late results. Only the Tk thread updates
widgets. Report, Evidence and JSON advance through windows of at most
32,768 characters. Previous and Next (Ctrl+Page Up and Ctrl+Page Down)
continue within the current host page before crossing a page boundary.
A case can span parts. Export uses the complete result. Tab into a report,
use F6 to select a source link, Enter to follow it and Escape in the editor
to return. The tree provides keyboard access to the graph's declarations.

## Control and evidence

| Command | Effect |
| --- | --- |
| `start(revision)` | Prepare the VM on first use and return a target and initial status |
| `control(target, version, action)` | Admit one action at the current run version, then return updated status |
| `release(target, version)` | Retire the live run and its grants. Preserve its source, audit history and any saved branch points |
| `checkpoint(target, version)` | Save an immutable branch point and return its ID, engine image length and SHA-256 digest |
| `branch(target, checkpoint)` | Restore the saved target into a separate paused run at version zero, including any scheduled edit |
| `snapshot(target)` | Get a fresh authorised view and cursor at position zero |
| `changes(target, cursor)` | Get the successor view and any new permitted trace records |
| `inbox(target, route, offset)` | Page delivered messages on one permitted archived route |
| `columns(target, version, offset)` | Read account owner, unit and balance columns plus tagged state cells under one version |
| `series(target, name, first, periods, offset?, evidence_offset?, version?)` | [Replay one authorised period window](#read-period-series) |
| `trace(target, offset)` | Page committed records, including market events for market outcomes |
| `explain(target, index)` | Resolve a record, route, proposals, source binding and replayed call when present |
| `compare(left, right)` | Compare targets in trace order, with first divergence and final summaries |

An action is a JSON object with `kind` and the following fields.

- `resume` takes inclusive `through` and `quantum` of one or more engine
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
A successor includes the entire accumulated delta. If the caller opts into
a positive lag budget and the delta exceeds it, `gap` requires
a new snapshot. After a lost reply or invalid cursor also resynchronise.
Read retained history separately in pages of 256. Select full retention
when every decision must remain inspectable.

To explain a kernel call the host walks the accepted lineage backwards
to a verified checkpoint ending before the record, or to the beginning.
`replayed_from` gives the first trace offset replayed. A sibling image
cannot stand in for the selected run. The host checks the replayed
records through the selected event and its market payload before
releasing the activation. `layout` maps input slices to named boundaries. The catalogue
lists declared premises. `referenced_premises` identifies direct references
from the enclosing declaration and selected outputs. Neither set is a
minimal support proof. The first difference compares retained outcomes.
Final summaries separately compare clocks, sequence, balances, state,
pending count, evidence, changes and trades. Summary arrays preview the
first 256 entries. Use `balance_count`, `state_count`, `change_count`
and `trade_count` for full lengths. The summary `digest` covers the
four complete arrays. Neither comparison substitutes for an engine
checkpoint digest.

## Recovery and capacity

Audited commands reserve capacity before mutation. An explicit audit
budget charges canonical command bytes and 68 bytes of framing in memory
or in a legacy store. New stores charge 80 bytes of framing and the size
of any embedded image. Commands at least u32::MAX bytes long use that
length marker and an additional little-endian u64 length word. Images
that cannot fit the optional image field are recovered by replay. On `audit_full` reads remain available. Restart
with a larger audit budget for a durable store.

For safe retransmission choose an application-unique `retry` string
of nonzero length before sending an audited command. Use it on the
envelope, outside `command`. An identical canonical command returns its
original reply, including the original version, even after restart.
Reusing the ID with different arguments fails with `retry_conflict`.
IDs appear in the owner's audit view. Keep secrets out of them. Without
an ID, inspect the audit before retrying an uncertain change.

```python
start = owner.call("start", revision=1, retry="experiment-28/control-1")
run = owner.attach(start["target"])
```

With `--store`, the file is exclusively locked. Version `MRLOG002`
records a little-endian u32 length, UTF-8 command (or retry ID and command
as a pair), 32-byte result digest, u64 charged history growth, u32 image
length, optional economic image and 32-byte chained SHA-256 checksum.
Legacy `MRLOG001` omits growth, image length and image and keeps that
layout on append. Sync precedes acknowledgement. Storage failure fences
the host. Without a file, state lasts for one process.

Recovery verifies the complete chain and rebuilds source and lineage.
A checkpoint with no continuation or scheduled edit can carry an image
when it fits the remaining log. The runtime validates it against the
plan. The host checks the checkpoint reply against its recorded digest.
Covered controls reconstruct versions and ancestry without executing
their economic transitions. Controls with retry IDs require their
original results, so replay includes the prefix needed to recover them.
Uncovered commands replay with result checks. Restart with the same
executable and sufficient budgets. A bad record, torn tail, incompatible
replay or over-budget history fails closed. Obtain fresh grants and
snapshots after restart.

Keep the store private. It contains model inputs and no session keys.
Checksums detect accidental corruption. A trusted storage owner must
prevent replacement, truncation to an older complete prefix and hostile
rewrites. This release offers no cross-version journal migration.

Pipe requests end with a newline. Unterminated frames close the transport.
Document, revision, executor, session and checkpoint counts grow with usage.
The host applies admission estimates when given a memory budget. Inspect
`list.memory` for retained reservations and the limit in bytes. Admission
prices source, encoded input, prepared execution, history growth, saved
images and temporary work for compilation, studies, comparisons and
explanation. The [pricing rules](../../crates/millrace-host/src/budget.rs)
are scheduling estimates. They cannot bound RSS, allocator slack, all
nested payloads or compiler caches. A failed reservation returns `memory`.
When the user requests memory accounting, charge preparation against the
model reservation for each selected revision and charge attachments by
encoded and decoded size. Series, explanation and comparison costs follow
the selected live states. Charge the shared executor handles once per
active revision. OS stack reservations are outside this accounting.
Charge the retained derivation by allocated step capacity. A requested
step count is a logical stopping condition and requires no preallocation.
After live-run reservations, the residual allowance covers both reports
together. Charge each retained trial by populated input and output map
sizes, include bit-packed candidate partitions and certificate removals,
and check large page estimates against available headroom. Exhaustion
returns `memory` without presenting a partial verdict. The serial host
keeps one result across reads of the same study. A different study or
other command evicts it before new evaluation.

Study comparison aligns rows by ordinal and populated cells by declared
name. It checks borrowed cells and proof structures in cancellable chunks.
Only the first unequal row pair, contexts and diagnostics need encoding
in the reply. Two typed evaluations still contribute to peak memory.

A save checks the pending index and encoded image before allocating the
output and can return `capacity`. A history refusal during execution
reports exhaustion before commit of that batch. Earlier batches remain
committed. Release unused runs to reclaim their reservations. The last
live run of a revision also releases the executor. IDs are never reused.
Saved images and source remain available until the host is discarded.

## Read period series

From the repository root with `clients/python` on the Python import path,
use the [circulation job](../../examples/dynamics/turns-series.json).

```python
import json
from pathlib import Path
from millrace import Connection

with Connection() as owner:
    source = Path("docs/language/examples/turns.mr")
    job = json.loads(Path("examples/dynamics/turns-series.json").read_bytes())
    model = owner.build({source: source.read_text(encoding="utf-8")}, job)
    run = owner.start(model["revision"])
    run.advance(172799)
    print([r["value"]["Money"]["minor"] for r in run.series("family.cash", periods=2)])
```

This returns 200 and 100 minor units. The Python iterator reads one window
starting at zero-based `first`, with a positive period count (default 256).
The wire operation `series` takes these fields plus `target` and `name`.
Each response has at most 256 rows. Follow `next` as `offset` with the
returned version. Participants can page completed scalar periods using
the same offset without a version. The completed prefix is immutable
within a target. Follow `evidence.next` independently as `evidence_offset`
to page through source clauses and counts. Keep all other arguments fixed.
Changing the run invalidates the continuation.

A request defaults to owner-only. A research grant on this target can
read only requests explicitly labelled `"Research"`. A participant grant
requires the matching `{"Actor": id}` label on its own account balance
or an archived incoming route's publication or count. The participant
receives scalar rows without request indices, control version, private
definitions or contract evidence. Unknown and forbidden names both fail
with `denied`. A grant never follows a branch.

The worker replays accepted controls from the branch origin under their
original admission budgets and checks the resulting cut against the live
run. The replay is cancellable. No queue or reader state accumulates
between requests. A page costs one replay and one temporary run plus
control history references and reducer scratch. A slow client can delay
commands while the worker is busy. For bulk analysis prefer the
[single-pass CLI export](series.md).

## Private study inputs

`study_inputs` accepts a sequence of pairs of logical dataset name
and hexadecimal file contents on the private owner connection. It
requires each lookup source exactly once. An extra, missing or duplicate
name fails. A sample with no lookup needs no attachment. The bytes
supply the declared physical format and pass through the same mapping,
window planning, decoder, validation, selector and study runner as the
CLI. Neither the source location nor a filename supplied by the requester
is opened. Research and actor grants cannot issue this command.

The command does not journal inputs or insert results in the ordinary
study cache. The first page carries `context.observations`. Each entry
identifies the port, logical source, knowledge tick, snapshot digest and
number of reads. For an additional page, submit the same complete inputs.
The Python client accepts a dictionary of byte strings via `inputs=` on
`study_page`, `study` and `export_study`. The user controls export. A
report can contain observed values.

Validate all supplied attachments and retain one projection per selected
source. The provider applies explicit caller budgets across decoded rows.

## Offline study capture

A `.mrb` file records one study invocation. The host checks a bounded,
SHA-256 protected header with the entry module, exact authored documents
and file numbers, study name, typed method options, executable identity,
platform, byte lengths and individual SHA-256 input fingerprints. The
executable pin covers the embedded library, decoding, policy defaults,
numerical methods, tolerances and driver implementations. A different
binary requires a new capture. The digest provides integrity for a
trusted project. It provides no publisher authentication.

The study reads a private disk spool. Capture and replay use fixed
256 KiB copy buffers. A header length of u32::MAX introduces an extended
little-endian u64 length. Decode incrementally from the actual stream.
Only data bindings used by the requested workflow enter the spool.
Fitting selects the training source including its scoring partitions.
Reference replay checks all required bytes under a separately supplied
root. Embedded replay reads only the archive. Extraction uses generated
filenames. A damaged, extra, missing or different input blocks execution.
Shutdown drops the spool. Budget disk for staged inputs and, for embedded
publication, a second copy in the destination directory.

After successful execution the CLI publishes a new archive exclusively.
Archive and result dataset destinations commit independently. Check
the exit status before consuming either. JSON reports wait for archive
publication. A JSON Lines client must wait for the terminal status.
A saved support cursor resumes a search separately. Archive replay
restarts a job from its initial state.
