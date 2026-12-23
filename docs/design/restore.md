# Branches and restore boundaries

M2.2.1f defines the contract for M2.3. The current runtime can start
independent runs, retry a batch and replace a numerical worker. It has
no durable checkpoint or live fork API yet. This contract specialises
[execution §8](execution.md#8-replay-failure-and-client-control) and
[AR05](architecture.md#ar05-bulk-storage-and-specialised-representations)
for a fixed calendar, conditional notices and numerical checks.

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
A notice-only commit need not advance the external calendar. A batch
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
4. The next instant is the minimum over the external suffix and pending
   routes. Count deliveries separately from batches. Validate the latest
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

Start M2.3 with a contiguous private copy of committed mutable columns
when an explicit restore needs an independently writable run. Share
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
runs, including the cost of a long-lived parent. Repeat the funding case
after request creation and before approval when M2.4 adds it.
