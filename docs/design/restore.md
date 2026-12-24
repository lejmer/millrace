# Branches and restore boundaries

M2.3 implements exact replay and branching for a pinned experiment
through [ReplayContext](../../crates/millrace-runtime/src/replay.rs).
This contract specialises
[execution §8](execution.md#8-replay-failure-and-client-control) and
[AR05](architecture.md#ar05-bulk-storage-and-specialised-representations)
for a fixed calendar, conditional notices, draw requests and numerical checks.

## Checkpoint format v1

The [two-process C7 example](../../crates/millrace/examples/replay/main.rs)
uses a checkpoint between payment and the deadline check. Both processes
build compatible plans and supply the same immutable data. The host owns
the durable model, calendar and data revisions. Give changed authored
premises, host binding rules or external data new revision IDs even if
the current selection ignores them.

1. Bind checked opening balances and optionally one prepared numerical
   model, its ordered roster, initial typed columns and logical result
   capacity. `ReplayContext::new` checks the plan pairing and computes
   compatibility stamps once.
   Keep the input column order stable. A new VM width is allowed.
2. Start a run with an experiment-unique ID and a byte budget. For ordinary
   roots the host may also activate independently. For scheduled checks
   supply and edit only declared external and intervention columns.
   A successful edit is a recorded command even if evaluation fails.
   Journal exhaustion returns `CheckpointError::Capacity` before the
   affected edit or activation publishes. Earlier edits stand. Capture
   at that boundary and restore with more suffix space to continue.
3. `checkpoint()` seals the used command prefix and a verification
   record. `save` creates a sibling with a .partial suffix, writes and
   syncs it, then renames it over the destination. An existing partial
   file blocks a new writer. Inspect that file before removing it.
   Use one writer per path and a filesystem supporting same-directory
   replacement. Directory persistence across power loss depends on the
   host filesystem. The API does not sync directory metadata.
4. `Checkpoint::load` bounds file size before allocation.
   `from_bytes` checks the envelope of an existing slice. Only
   `ReplayContext::restore` checks the supplied context and replays
   into a private candidate. Reuse a compatible prepared program or
   prepare one again. The caller must supply a backend that implements
   the exact contract. Restore checks every recorded numerical output
   and replaces the replay worker before live use.
5. `ReplayContext::branch` performs the same validation, records the parent ID,
   settlement position and checkpoint checksum, and starts an independent
   suffix. The caller assigns unique IDs across siblings. Branching
   permits authorised future edits under the same plan. A priority or
   calendar change requires a separate experiment.

### Live branches in M2.5f

[BranchPoint](../../crates/millrace-runtime/src/replay/branch.rs)
borrows a committed run and creates one ordinary checkpoint. Borrowing
prevents the parent from advancing during reuse. The host can save the
checkpoint or create children without decoding the prefix. Each child
inherits the exact pinned context, parent tuple and additional journal
budget rules of `ReplayContext::branch`. No change to MRCP0001 is needed.
A live copy trusts the running engine and its prepared kernel. Use
`restore` for verification, including after loading a file.

Preserve balances, successful deliveries, principal, event positions,
issued and pending effects, latest records and numerical evidence.
Copy current inputs separately from the frozen selection. A recorded edit
can precede the next publication. Allocate fresh private workers, write
sets, provisional buffers and queue scratch at their checked capacities.
Unpublished approvals and failed results cannot become child state.

`BranchPoint::first_divergence` skips the common history only if both
journals still reference this exact sealed allocation and both runs have
the same revisions, opening binding, prepared model, instance and column
slices and capacity. A freshly decoded checkpoint, a different cut or a
different binding uses `ReplayRun::first_divergence` from the start.
Run IDs, checksums and equal final results alone never authorize reuse.
Each comparison cursor starts with a private copy and reads only its
suffix up to the absolute settlement position. The one-based offset
counts all prior settlements plus independent activations. Joint commits
count once. Recovery reconstructs that extra counter from the journal.
Both paths use the same record comparator. Inbox comparisons still replay
the full reader-visible history.

### Durable representation

The [envelope](../../crates/millrace-runtime/src/replay/checkpoint.rs)
uses the eight bytes `MRCP0001`, sixteen little-endian u64 fields,
the used journal bytes and a final little-endian u64 checksum. The
fixed overhead is 144 bytes. Fields in order are the exact-engine
contract version, model, calendar and data revisions, settlement,
numerical and binding stamps, run ID, parent flag, three parent fields,
settlement, activation and external counts, then a state checksum.
Absent parent fields are zero. The [stamps](../../crates/millrace-runtime/src/replay/manifest.rs)
cover selected semantics and initial data independently of worker width
and machine addresses. These checks detect accidental mismatches.
Use trusted files and pinned input revisions. Checksums do not
authenticate a writer.

The [journal](../../crates/millrace-runtime/src/replay/journal.rs)
prefixes each command with the number of already committed settlements
and a tag. Unsigned variable-length fields use canonical LEB128.
Edits carry column, row and stable instance identity, a type tag and
one or two exact 64-bit words. Activation records distinguish independent
and joint work. Dense selections identify a range in the pinned roster.
Sparse selections preserve each row and stable ID in order, including
duplicates. Record the typed output words in root order. Fixed bindings,
units and assumption revisions stay pinned to the numerical plan.
Only reserved storage is written during a commit.

Calendar-only gaps require no per-event records. The deterministic
calendar, opening values, ordered commands and commit count define the
entire prefix. The state checksum covers balances, successful request IDs,
external progress, pending work, next instant and the latest settlement
evidence. The closed instant and queue indexes are derived. This keeps
files small at the cost of executing prior work again on restore.
See the [measurements](../benchmarks/checkpoints.md).

For [scheduled advances](execution.md#scheduled-advances-in-m24), the
settlement stamp also covers the offer use, guard, accounts, debt ID and
request route. The state checksum covers principals, pending requests
and the latest decisions' delivery identities. The same v1 envelope
suffices because deterministic re-execution recreates each request.
A checkpoint immediately after delivery of the offer restores one
pending request and zero principal in the funding example. A rejected
or suppressed request cannot reappear. Calendars without advances retain
their M2.3 stamps.

M2.5d includes the guard kind and either the stable claim ID and
disclosure polarity or both ordered money sources with stable account
IDs. The reconstructed delivery includes the response instant. A
guard change invalidates a checkpoint even before any offer arrives.
Earlier advance stamps are incompatible. The checkpoint envelope and
calendars without advances are unchanged.

### Check origins in M2.5c

The numerical stamp includes the check reader, inbox, sender, currency
and each input's origin, including the stable account ID for pre-batch
cash. The existing plan fields identify units, columns and output uses.
The settlement stamp pins delivery identities, occurrence and availability
times, payloads and permissions. A change of source invalidates a checkpoint
even if values and host revision labels coincide. Plans without a scheduled
check retain their previous encoding.

A scheduled activation uses one joint command in the v1 envelope.
Regenerate the observations at that boundary. Only initial host columns
and successful host edits need external values. Resolve each edit's
column against the pinned source to distinguish an external observation
from an intervention. Reject an edit to a derived column, a missing
joint activation or an activation at the wrong delivery. Recompute
the output words and verify them before returning the restored worker.

### Inspection and comparison

Lend `SettlementRun::recipient(reader)` after authenticating the reader.
This handle has no queue, unrestricted reader argument or outcome access.
It exposes permitted current balances and admitted messages from the
latest settlement. A privileged [trace cursor](../../crates/millrace-runtime/src/replay/trace.rs)
reconstructs the ordered commits from the beginning with a private
worker. Each item distinguishes a settlement, numerical activation or
both. It includes all external contenders, issued and delivered notices, outcomes
and numerical evidence through the corresponding batch views.
For a numerical commit, follow `TraceCommit::plan` to the input slots
and their origins. The settlement inbox identifies the actual delivery.
When earlier trace fields agree, a changed scheduled source produces
`Difference::Observation` at the first affected activation even when
both input values agree.

`ReplayRun::first_divergence` streams two traces from the opening.
It reports the first different
combined commit, both settlement instants when present and the differing
records. It compares external records, delivered notices, new draw requests,
loan decisions, each payment decision and its issuance, then numerical
evidence. On a payment mismatch it recovers
the two pre-states by replaying the common prefix and returns use IDs,
priority, payer, payee, amount, disposition and balances. An ended trace
differs from a longer one. Run IDs and unused model differences alone
do not count as different economic events. Compare experiment revisions
separately to identify the intended intervention.

### Notice evidence in M2.5e

`SettlementBatch::issued_notices()` derives creations in payment order
from committed paid uses. It joins each paid claim to its optional
route. The route and the payment instant reconstruct exactly the message
later returned by `delivered_notices()`. A refusal, duplicate or already
settled claim cannot issue a notice. Abandonment publishes no evidence.

For matching payments, `Difference::NoticeIssued` compares the two
reserved uses, including their occurrence, delivery, claim, source,
recipient, inbox and times. A missing route on one side leaves that side
empty. Match the payment first so an omitted notice cannot shift a later
one onto the wrong claim. Shared plans with equal payments imply identical
issuance. Neither comparison scans the pending set.

`ReplayRun::first_inbox_divergence` is a host operation. Authenticate the
same reader for both histories before selecting a single inbox. Compare
only nonempty visible batches in delivery order, using the same filtering
as `RecipientView`. A hidden commit or a longer history with no new
visible message produces no difference. `InboxDifference` contains only
the two delivered records, with an absent side when appropriate. Keep
the runs, replay diagnostics and global commit counts private.

In the [funding pair](../../crates/millrace/tests/funding/notice.rs)
C7 pays at 16:01 on commit five. The privileged comparison sees delivery
104 scheduled for 16:02 versus 16:03 immediately. The policy sees
nothing at that boundary. After each run's sixth commit it can compare
the two delivery times. A different reader sees neither. With no cash
to settle C7 the changed route produces no difference in either view.

## One consistent boundary

The runtime captures a logical batch only after publication is complete
and before another attempt or unrecorded input edit. The initial boundary
has no instant, no latest results and zero sequences. Represent it
explicitly so a real commit at second zero, batch zero stays distinct.
After publication, the closed instant includes **both second and batch**.
A pause, horizon or inspection does not advance it.

A settlement with a staged check has one publication boundary. Capture
both halves or neither. An abandoned or failed attempt yields no new
boundary. Preserve the previous publications even if scratch holds newer
values. Working input edits survive abort today. Before capture, either
record them as authorised inputs with their application position or
return to the recorded working state. Never claim that frozen evidence
contains the next input values.

Keep settlement, external calendar and numerical sequences distinct.
A notice or draw alone need not advance the external calendar. A batch
without a check need not advance the numerical sequence. An independent
activation can advance that sequence alone. Record which publications
belong to each commit. An empty successful activation has a sequence
and zero positions. It differs from no activation.

## Ownership and reconstruction

A checkpoint can embed logical data or name immutable, versioned data
whose availability and identity are checked on restore. Pin everything
needed for the life of each retained checkpoint and branch. Losing the
last reference must release its storage. A reference into a mutable run
cannot satisfy this rule.

| Owner | Preserve or pin | Reconstruct or discard |
| --- | --- | --- |
| Shared model and plan | Validated model, premises and use identities, root order, calendar including ranks, permissions, claim priority, arithmetic and execution contract | Resolve stable IDs to the current plan's slots. Rebuild compiler indexes, bytecode, masks and skip targets. |
| Experiment | Checked opening binding, immutable input history, revisions, command order and any coupled drivers | Revalidate complete account order, currency, schema and domains. Opening values alone cannot replace current balances. |
| Private runtime | Run and parent boundary identities, sequence positions, closed instant, committed balances by account, successful request delivery per paid claim, current population IDs, row order and typed columns | Rebuild queue and request cursors, issued summaries and next pending slot. Preserve logical limits that affect acceptance. Spare capacity has no economic meaning. |
| Evidence | Ordered committed records or a pinned replay prefix, latest settlement outcomes and authorised deliveries, exact numerical selection order, frozen IDs, inputs, outputs and revisions | Recreate borrowed views, counts and latest records from checked evidence. Recompute explanations from the original inputs and plan. |
| Private workspaces | No provisional values | Create empty write sets, position maps, unpublished buffers, worker banks and temporary views. Rebind the published data independently of buffer index. |

The runtime coordinates capture and publication. Accounting owns validation
of the ledger and successful requests. Storage owns typed row and evidence
buffers. Execution IR supplies plan-local mappings. Backend preparation
provides clean workers. The protocol exposes authorised projections.
A result export cannot grant permission to restore or see the full ledger.

## Derive the fixed schedule

For this model the consumed work is a complete prefix of logical instants.
At the initial boundary all external deliveries are pending and no claim
is paid. At a later boundary T use the following rules.

1. Reconstruct the external prefix with availability at or before T and
   the corresponding ledger request prefix in validated order. Count
   external batches independently. Include ranked contenders in the
   privileged trace and apply inbox policy to recipient views.
2. Resolve each paid claim's stable request delivery against that prefix.
   Require the same claim, occurrence and successful disposition exactly
   once. Settlement time is the **availability of the successful request**.
   A refused request can share its occurrence with a later successful one.
   A timestamp or a paid bit alone loses the delivery identity.
3. For each paid claim with a route, require notice availability strictly
   after payment. Mark it issued even if already delivered. Availability
   greater than T means pending, equality means visible in the latest
   batch, and less means historical. Ignore unpaid declarations. Rebuild
   the issued bitmap, summaries, count, minimum and latest due span in
   plan order. A gap between issued slots can remain unissued.
4. For each admitted offer through T, reconstruct disclosure at its
   delivery instant. On exercise, the request remains pending exactly
   until the next logical batch. Recover the decision from opening cash
   in that batch. Mark a loan funded only after successful posting.
5. The next instant is the minimum over the external suffix, pending
   notices and generated requests. Count deliveries separately from batches. Validate the latest
   settlement instant and sequence against the ordered union of committed
   instants. Count a mixed batch once. Rebuild the latest request statuses
   from evidence, including refusals and duplicates. Final balances alone
   cannot explain those decisions.

The [independent test](../../crates/millrace/tests/settlement/boundary.rs)
derives pending work from authored deliveries, committed payment IDs
and T before and after abandoned attempts. C7 fails at (1, 0), receives
funding at (2, 0) and succeeds at (2, 1). At (5, 0) the C7 notice is
visible and the funding notice at (5, 1) is still pending. After that
last commit there is no pending work and the latest notice remains visible.

These rules rely on the current closed calendar and one-shot routes.
Future arbitrary events require their own stable identities, payloads,
ordering and cancellation state. Persist unread observation state when
reads have economic effects. Also preserve any driver refinement,
hazard, guard or solver history needed for the next decision. Rebuild
a heap from live entries, excluding stale predictions. Reject a format
that cannot represent a required capability.

## Restore and invalidation

Validate into a private candidate. Bound counts, lengths, conversions
and requested capacity before allocating. Check format and manifest,
identity coverage, referential integrity, ordered prefixes, exact numeric
domains and balances against postings, and evidence against its committed
sequence. Reject missing, duplicated, reordered or truncated records.
Verify the reconstructed next work and prepare fresh scratch. Expose the
candidate only after every check succeeds. On failure report the first
incompatible field or economic identity and leave the live run intact.
An incomplete write must never replace a usable checkpoint.

| Change | Action |
| --- | --- |
| Same model, run and input history | Resume at the next unconsumed boundary. A replayed prefix cannot emit a second payment or notification to a subscriber. |
| Different width, backend, layout or cache state | Rebuild private representations. Require compatible arithmetic, failure order and exact decisions before resuming. Preserve the recorded logical capacity or reject insufficient resources. |
| Different opening cash, seed or pre-boundary inputs | Start a new experiment or replay from a common earlier boundary. Share only compatible plans. |
| New command or runtime parameter after the boundary | Validate its authority, domain and effective instant. Record it in a child history and invalidate dependent future results. Leave earlier evidence pinned. |
| Changed priority, route, calendar, topology, specialised assumption or permission | Invalidate dependent analysis, plan and preparation. Reject exact resume. Any explicit migration belongs to a new experiment. |
| Expired trace prefix, missing data revision or unsupported contract | Reject before publication. A fallback, default value or fresh seed cannot fill the gap. |

## Branch isolation and costs

M2.3 reconstructs contiguous private columns for each writable restore. Share
immutable model data, checked bindings and sealed history prefixes.
Record parent identity and commit position, give each child a distinct
identity and append only to its own suffix. Equal sequence numbers in
siblings do not identify the same record. Retain the old revision behind
each explanation. Dropping a parent, evicting code or advancing one
child cannot invalidate a sibling. A stored, inactive checkpoint needs
no live worker or duplicate provisional buffers.

A full capture or restore can visit all represented state. Budget the
source, candidate, retained history, rebuilt indexes, validation and
encoding buffers during overlap. Report bytes read and written, peak
memory, allocations, teardown and latency separately. Charge any replay
from an earlier prefix to restore. Keep this work off ordinary sparse
commits. A mandatory trace needs bounded buffering and backpressure
at a commit boundary.

The [branch comparison](../benchmarks/review.md#copying-or-sharing-balances)
favours shared chunks for many sparsely edited siblings. A paged layout
adds a page table per child, allocation on first write and extra work
for dense changes. Before using it in the runtime, reserve or prepare
all dirty pages before publication, account for retained ancestors and
prove the ordinary allocation-free path. Never make a first-write
allocation part of an otherwise infallible joint commit.

## M2.3 acceptance checks

Use uninterrupted execution as the reference. At each cut, discard the
original run, rebuild from stable identities with a fresh preparation
and compare both the immediate view and every remaining commit. Also
keep the source alive in separate branch tests to expose aliasing.

| Cut or perturbation | Required result |
| --- | --- |
| Initial, between batches of one second, after last work | Preserve no-result versus empty-result, later same-second work and final views. No phantom sequence increment. |
| Before payment, after payment but before disclosure, immediately after disclosure | One debit, credit and discharge. One notice at its declared time. No early disclosure or second delivery. |
| Refusal then delayed success, mixed external and notice batch, inactive route gaps | Preserve successful delivery ID, actual occurrence time, recipient order, outstanding claims, counts and next instant. |
| Late overflow, abandoned joint check or invalid sparse row | No partial checkpoint. Retry from the last commit with empty posting and VM scratch and compare the first diagnostic or full success. |
| Reordered and repeated rows, edited working columns, empty activation, replaced worker and different width | Match ordered IDs, typed roots, frozen inputs, explanations and failure precedence. Poison unused scratch in tests and compare against fresh storage. |
| Two children and a retained parent | Interleave retries, an authorised child-only change and a sibling commit. Drop branches in different orders. Earlier views and untouched suffixes agree exactly. |
| Mismatched revisions, missing evidence, bad lengths or stale IDs | Reject with a diagnostic before any live state or visible trace changes. |
| Changed priority in a separate experiment | Identify the intended input change separately from the first different committed decision, including use IDs, pre-state and ordering rule. Privileged evidence stays out of recipient views. |

Measure capture, load, index reconstruction and continuation separately
for dormant, sparse, backlog and wide cases. Compare one and eight live
runs, including the cost of a long-lived parent. The [funding tests](../../crates/millrace/tests/funding.rs) repeat this
at every cut, including after request creation and before approval.
