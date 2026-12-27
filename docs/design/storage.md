# Storage and computational cost contracts

[AR05](architecture.md#ar05-bulk-storage-and-specialised-representations)
and [P01–P09](performance.md) apply throughout Millrace. Use this contract
to choose layouts, review changes and decide whether a milestone passes.
The [M2.2.1a measurements](../benchmarks/storage.md) describe the starting
implementation. The requirements below also cover capabilities that have
yet to ship.

## Who owns each byte?

A mechanism can refer to data in several rows. Charge each allocation to
one owner and include the period when old and new representations coexist.

| Lifetime | Contents and owner | Reuse and invalidation |
| --- | --- | --- |
| Model revision | Semantic IR, premises, ports, use sites and stable economic identities | Frontends and analyses share definitions. Pin dependent revisions. |
| Plan revision | Execution IR, typed slots, ordering, access rules, layout and static indexes. Backend preparation owns its derived program. | Compatible runs share these tables. Rebuild only affected selections when assumptions or structure change. |
| Experiment configuration | Validated initial columns, external history and driver bindings | Share immutable values across compatible starts. Bind to the plan schema and record their identities in the manifest. |
| Run | Current balances, claims, observations, dynamic links, clocks, pending work and driver or solver state | Isolate mutations. Changes become visible at an economic commit boundary. |
| Worker or active batch | Gather buffers, registers, trial values, proposals, reconciliation and temporary indexes | Reuse by capacity. A batch can outlive a worker call. Replacing scratch between commits must preserve the next result. |
| Evidence | Committed outputs, decision inputs or reconstruction references, ordered events and checkpoints | Retain according to the replay and explanation contracts. Bound viewer buffers independently. |

Model IR declares the meaning of an opening balance. Execution IR describes
its binding. The experiment supplies a checked value. Unless a compiler
pass specialises on that value, changing it must leave the plan reusable.
Check identity coverage, currency, domain, account order and schema on
binding. A stale mapping must fail before a run. Keep defaults usable
through the Rust builder and the same direct IR path.

### Memory accounting

Report the following terms separately, including live lengths and reserved
capacity where they differ.

- Count shared definitions, plans, prepared programs and initial data once
  per distinct live revision. Include analysis tables retained by clients.
- Sum private state, indexes, pending work, publication buffers and private
  evidence over **live runs**. Charge shared pages once, including pages
  pinned by older branches or snapshots.
- Sum worker scratch over **live workers** and provisional storage over
  **in-flight batches**. A paused branch need not retain a worker.
- Include temporary lowering, sorting, migration, snapshot and export
  allocations in the peak for their actual overlap. Report process peak
  separately from allocator requests and logical bytes copied.

An experiment with eight live runs and one worker should expose eight
sets of private state, one shared plan and the actual number of scratch
buffers. Repeat with multiple workers when parallel execution exists.
A single oversized batch needs an explicit retention or reclamation policy.
Capacity exhaustion must preserve the previous commit. Reject with a
diagnostic or grow in accounted blocks before publication.

## Cost by operation

Let N be the population, A active rows, E affected relationships, R due
requests, P accepted transfers, U distinct touched accounts, H declared
conditional deliveries, Q outstanding dynamic events and D due deliveries.
Include selection, validation, publication and evidence in end-to-end costs.
The table specifies targets and the evidence required to accept a layout.

| Operation | Cost contract | Boundary case to measure |
| --- | --- | --- |
| Resolve and read | O(1) from a validated dense slot. Charge stable ID resolution separately. | Repeated access, missing IDs and invalidated slots |
| Evaluate a population | Work proportional to selected rows and executed operations, plus required reductions. Bound worker storage by kernel width and live values. | Dense, sparse, reordered, empty and partial blocks |
| Traverse relationships | Visit affected endpoints and relevant index ranges. Charge initial construction and incremental maintenance. | One default with high fan-out and many unrelated links |
| Stage a closed transfer | O(1) ledger work for one resolved claim and two accounts. No N-sized scan, snapshot or reset. | Large unrelated population, rejected claim, overflow and retry |
| Reconcile shared accounts | Target O(R + U) on fixed groups. Account for group indexes and their construction. Compare against sorting O(P log(P + 1)) changes. | One payer, one payee, scattered payees and mostly rejected requests |
| Abort | Discard a provisional write set without walking the population. Target O(1) cursor discard. Charge any undo work to the attempt. | Abort after validation and with a large due set |
| Select and publish deliveries | Fixed calendar cursor plus O(D) traversal. Skip inactive ranges in conditional schedules. Bound dynamic insert/remove by O(log(Q + 1)) with a heap or document an alternative. | Idle gaps, one outstanding, backlog, simultaneous burst and cancellation |
| Branch and restore | Charge snapshot metadata, indexes, dirty data and reconstruction separately. Measure a full copy as the dense baseline. | Many read-only branches, sparse edits, dense rewrites and long-lived snapshots |
| Explain and export | Charge mandatory evidence to commits. Scale optional projection with selected results and realised dependencies. | No clients, one decision and a stalled viewer |

For fixed capacities, repeated execution, refusals and retries must have
zero allocator traffic. Report unavoidable growth separately. Any new
index must justify its build time, bytes, access pattern and lifetime.
Elapsed time alone cannot establish a complexity bound.

## Choices to test before M2.3

### Stable identities and compact tables

Keep stable IDs across plans, traces, manifests and external clients. Map
them to typed slots within a validated revision. A narrower slot requires
checked construction and a documented limit, including any reserved value.
Exercise the last legal index and the first rejected one without allocating
a maximum-sized table. A recycled dynamic slot needs a generation check or
equivalent protection. Never let physical order settle an economic tie.

Keep commonly co-read fields together. Measure separate tables for sparse
reader permissions and notice routes. Preserve the exact settlement instant
even when a status bit suffices for most reads. Retain the occurrence and
delivery identities of each request when removing duplicated fields. Check
actual Rust layout and end-to-end access cost after every compaction.

### Settlement layout in M2.2.1b

The [plan tables](../../crates/millrace-execution-ir/src/ledger.rs)
use [typed slots](../../crates/millrace-execution-ir/src/slot.rs) with a
checked one-based u32 representation. Zero denotes absence. Each settlement
account, claim and calendar table supports at most 4,294,967,295 rows.
The highest legal zero-based index is 4,294,967,294. Limits apply to row
counts. Stable IDs retain their full u64 domain. A plan with too many rows
fails validation before lowering. Optional reader and notice tables contain
one row per declaration. Readers follow account order. M2.2.1c puts
notice routes in delivery order and checks both directions of the
claim-to-notice mapping.

A request pairs a claim slot with a delivery slot. The calendar retains
the original delivery and occurrence IDs, time and route. Construction
checks offsets, membership, priority order and exact request coverage.
A run records the delivery that paid the claim. The availability instant
of that delivery recovers the exact settlement time, including the batch
index. This relies on M2.2's fixed request calendar. Future dynamically
generated requests need an equivalent durable reference or explicit
time. Never persist a private slot as an economic identity.

The plan excludes opening cash. The [binding](../../crates/millrace-accounting/src/opening.rs)
borrows the plan and owns one i64 per account. Its only constructor checks
the entire ordered input. Runs accept the binding alone, so there is no
second plan argument that could select another revision. Charge the
binding once per retained configuration and a balance copy to each run.
See the [measured comparison](../benchmarks/compact-settlement.md).

### Three sources of scheduled work

The runtime selects the least logical instant across the following sources
and freezes **one** due set. Apply the same authorisation, inbox and resource
rules regardless of origin. The economic commit publishes all effects once.

1. External facts use an immutable ordered calendar and private cursor.
2. A conditional delivery whose destination, ordering and time are known
   can share a plan entry. Compare a compact pending index with a bitmap
   and summaries of nonempty ranges. Record the actual occurrence instant
   on success. A zero bit cannot distinguish an unissued delivery from a
   consumed one on its own. Preserve the claim state and cursor or an
   equivalent reconstruction rule.
3. For events whose times or payloads are determined during execution,
   keep live records and compact queue references. Define cancellation,
   stale-entry reclamation and restore order before adding this path.
   Keep the same interface for continuous guard detection.

For occurrence clocks the roster is fixed. With C cursors, the
[deadline index](../../crates/millrace-runtime/src/dynamics/clocks/deadlines.rs)
stores twice the next power of two of C in u64 cells, including the
unused root offset. A disabled cursor has an infinite sentinel. The
root gives the next tick in O(1). A change costs at most O(log C)
and stops at an unchanged minimum. Traverse matching subtrees left
first to recover stable ties without removing any cursor until commit.
A full burst visits O(C) nodes. Restoring cursors rebuilds the index.
Only cursor values enter the checkpoint.

The [state write set](../../crates/millrace-runtime/src/dynamics/writes.rs)
uses a u32 reverse index up to the largest touched slot and a reusable
dense row log up to the maximum simultaneous writes. A row is live
only if it exists and points back to the requested slot. This permits
constant-time reset and lookup after growth, immediate duplicate
detection, and traversal proportional to the current writes. Both
capacities are bounded by the selected state layout.

[Payload packing](../../crates/millrace-symbols/src/payload.rs) checks
asset and currency identities and integer ranges before using compact
layouts. A wider field falls back to the ordinary typed sequence. Keep
the same wire order and the 32-byte payload and 96-byte delivery ceilings.
See the [matched measurements](../benchmarks/sustained.md#after-review).

Reserve for outstanding work and simultaneous delivery separately. An
immutable declaration does not justify a full mutable message in every
run. A static bitmap costs space in H even at zero activity. Measure it
against a sparse representation and include any materialised inbox slices.
No implementation may skip an event, disclose it early or depend on a
destructor running to restore a consumed delivery.

#### Conditional routes in M2.2.1c

Lowering sorts routes once by availability, recipient, inbox and delivery
ID. Each 48-byte row on the measured target includes the claim slot.
The [run index](../../crates/millrace-runtime/src/settlement/issued.rs)
uses one bit per route. Each higher level stores one bit per word below
it to mark which words are nonempty. One allocation holds all levels. For H declarations, start
with ceil(H / 64) words and repeatedly divide the width by 64, rounding
up until one word remains. H = 0 needs no allocation.

Only committed payments set bits. The least pending slot and count
separate future work from delivery history. Bits stay set so the latest
publication remains readable. All consumed slots precede the pending
minimum because each new issue is strictly later than its payment.
Stage finds the due prefix by skipping empty words via the summaries.
At most six levels cover the u32 domain. Commit advances the minimum
then merges the new issues. An abort needs no queue edits.

The [inbox iterator](../../crates/millrace-runtime/src/settlement/notices.rs)
bounds its search by the first and last **due** slot. A commit can fill
a gap before the old successor, so that successor cannot bound the
published inbox. All rows in the selected span share a logical instant.
For one destination, the count is already known. Otherwise binary search
isolates the address and a pass over its issued slots gives the exact
length. When that count equals the span of the route range, the reader
advances directly through consecutive slots. Otherwise it uses the
bitmap to skip unissued routes. Both privileged and recipient views
use this rule. Each read reconstructs one delivery from the route,
claim and successful request. No batch reserves a delivery array. See the
[measured sparse alternative and costs](../benchmarks/conditional-scheduling.md).

#### Scheduled advances in M2.4

For F offers with at most A simultaneously available, execution lowering
orders the [rules](../../crates/millrace-execution-ir/src/advance.rs) by
offer time, request recipient, inbox and request delivery ID. The amount
and parties come from the shared offer delivery. A second array of F
four-byte slots supports stable debt ID lookup in O(log(F + 1)). The
runtime advances a cursor only through due rules. A notice guard reads
one route time and at most one issued bit. A comparison reads two
amounts by slot. Both take constant time per due offer.

M2.5d stores the guard inline. On the [measured target](../benchmarks/policy.md)
each immutable row occupies 56 bytes, including 12 bytes for the guard.
The increase is 8F bytes shared by all runs. Direct notice slots remove
a claim lookup. The offer supplies the response instant through its
checked successor. No timing array, per-guard heap object or private
observation buffer is needed.

A request always reaches its lender in the next batch at the same second.
No intervening instant is possible. The [runtime](../../crates/millrace-runtime/src/settlement/draws.rs)
rotates three lists of at most A four-byte slots for the latest delivery,
pending requests and staged requests. A recipient lookup costs two binary
searches over the applicable list, followed by one reconstruction per
returned delivery. A suppressed offer adds no entry. The runtime keeps
the previous publication and pending requests intact during retry.

[Accounting](../../crates/millrace-accounting/src/loans.rs) reserves one
funded bit per rule, rounded to whole 64-bit words, and at most A approved
slots. A bit suffices for fixed, single-use, full-principal contracts
without repayment. Both creditor and debtor refer to the same position.
The four lists and bitmap require 16A + 8 ceil(F / 64) bytes of payload.
The checked posting capacity below uses B + A as a conservative bound
when ordinary payments and draws can coincide. A lone pair of distinct
endpoints needs no sort or grouping. Validate it in stable account order.

Since M2.5a the ledger owns the principal bitmap and approval buffer.
The runtime owns the three request lists. Resetting provisional postings
clears the approval length in constant time, including on idle stages.
The [accounting comparison](../benchmarks/accounting.md) accounts for
the fixed buffer descriptors in the ledger and the per-run payload.

The run allocates no draw payload when F is zero. Full checkpoint
verification visits the principal flags and outstanding request list.
See the [funding measurements](../benchmarks/funding.md) for private
state, construction, capture and execution costs.

#### Settlement scheduling in M2.5b

The immutable calendar records whether every delivery has a distinct
logical instant, including the batch number. An admitted serial instant
has exactly one delivery. Other calendars probe exponentially and then
bisect the final range. Finding a prefix of D deliveries takes
O(log(D + 1)) probes for a nonempty batch. The ledger can stop at one due
request when its validated maximum width is one. A serial request stream
can share a calendar with other simultaneous observations.

The settlement plan compares the last request time with the first
notice time. Strict separation proves that all payments precede their
routes, including when notice IDs permute the payment order. Otherwise
accounting checks the individual notice time on successful payment.
Neither proof changes what happens on refusal. Recompute both facts
from the ordered tables on construction. No checkpoint fields or
per-run indexes are required.

For a due notice, the minimum pending slot and count can establish that
the entire remaining suffix is pending. If the second slot is later,
only the first is due. If the last slot is due, the whole suffix is due.
Both checks cost constant time. Mixed groups and holes retain the bitmap
successor walk. Reading D deliveries still costs O(D). The runtime
serves disjoint external ports directly, skips empty draw lists and
expires the latest draw publication on the next commit even when no
new request is due. See the [matched probes](../benchmarks/throughput.md).

#### Joining dynamic work

When dynamic events arrive, compare the earliest valid dynamic key with
the fixed and conditional minima. Freeze all three sources at that instant
before evaluating any participant. Merge by address and the declared inbox
policy across sources, using stable identities for deterministic order.
Resolve ranks and conflicts once across the combined set. A source kind,
heap position or insertion order cannot break an economic tie.

Stage cancellation and insertion alongside postings. An intervention
cannot retract a delivery already frozen for this batch. New effects must
target a later logical instant. Publish queue edits, consumption and
economic changes together or discard all of them. Use generation-checked
handles, exclude stale entries from minima and counts, and budget their
reclamation at commit boundaries. Restore live records, times, identities
and cancellation state before selecting the next batch. Rebuild physical
indexes independently. The dynamic source remains future work.

### Posting and numerical execution

Compare precomputed account groups with an active write set for each
batch. A fixed index that visits every potential counterparty on a sparse
activation violates P05. Preserve opening-state reads, explicit priority,
widened reconciliation and all-or-nothing publication. Evaluate failed and
successful attempts. Avoid new per-account scratch in every worker.

#### Posting scratch in M2.2.1d

Let W be the maximum number of requests at one instant and B the maximum
number of distinct claims at one instant. The plan computes both during
request validation. Duplicate uses are adjacent, so no additional set
is needed. The fixed calendar and explicit priorities make the request
range contiguous. Exponential probes followed by binary search identify
the end in O(log(R + 1)) probes after checking the first request.

The [ledger](../../crates/millrace-accounting/src/ledger.rs) reserves two
W-byte decision buffers on the measured target. Each records just the
status in plan order. On success the staged buffer becomes the latest
trace. The cursor and trace length recover the corresponding request
range. Derive paid requests from the same statuses for notice activation
and claim discharge. A durable trace must retain the matching revision
or export resolved identities before replacing that publication.

M2.5e reconstructs [issuance](restore.md#notice-evidence-in-m25e) on demand.
Iterating a batch costs one scan of its committed decisions and one
optional route lookup per paid claim. The comparator already visits
those decisions and checks each matched paid route in place. Shared
plans skip the route comparison. No new queue, journal record or
per-payment payload survives a commit. The [comparison probes](../benchmarks/explanation.md)
account separately for the replay workers and owned numerical evidence.

The [write set](../../crates/millrace-accounting/src/postings.rs) uses
account slots assigned in stable ID order as group keys. For N accounts
and B > 1, use direct indexing when N ≤ B + 1. This covers a connected
set of B transfers while bounding index capacity by the work the plan
can schedule. Each slot maps to a candidate position in a compact list.
A position is valid only when the active list contains the same slot
there. Clearing the two active lengths invalidates all stale positions,
even after a failed attempt. No epoch wrap or population reset is needed.
Only accepted endpoints populate the list. Reconcile and publish U rows.
Check errors in stable account order by retaining the lowest invalid
slot. Each sum has at most a u32 count of i64 contributions and fits i128.

Otherwise sort only the 2P accepted deltas and fold equal slots in place.
This avoids a table sized by unrelated accounts. Both paths validate
conservation and absolute balances before the scheduler publishes any
write. Abort discards the attempt in constant time. Capacities remain
with the run until drop and never grow with the number of attempts.
See the [costs and control measurements](../benchmarks/posting-scratch.md).

#### Numerical execution

M2.2.1e keeps the checked expression plan and verified bytecode shared.
VM column descriptors borrow their first plan input. A straight-line
program needs no branch skip table. The bank payload remains bounded by
worker width and live registers. Do not mix per-plan and per-run costs.

Bind a population once. The binding map distinguishes missing columns
from columns already consumed by an alias. Two typed result buffers
protect the latest publication during evaluation. Only the committed
snapshot needs row identities. After all blocks succeed, gather IDs
and inputs in selection order, then switch the published result index.
A prepared check borrows the selection and input population until commit
or discard. Discard requires no copying or cleanup.

For N population rows and logical capacity C, the example fund retains
81N + 145C payload bytes before descriptors and worker storage on the
measured target. The capacity term includes 8C for IDs, 73C for inputs
and 64C for two sets of outputs. Allocate C for the largest logical
selection, independently of N and worker width. Repeats and reordered
rows each need their own result position. No per-position explanation
graph is retained. The borrowed view and an owned explanation have
different lifetimes and costs.

For the [scheduled C7 check](execution.md#scheduled-checks-in-m25c),
the shared numerical plan owns the reader, trigger and one mapping per
column in first-use order. The ledger already keeps accounts in stable
ID order. For K column inputs, lowering sorts B balance references
and merges them against A accounts once. The merge and sort cost
O(A + B log(B + 1)) time and O(B) temporary space. Structural column
checks use O(K log(K + 1)) time and O(K) temporary space at worst.
There is no second account index. The checked mapping is shared across
compatible runs. Different account ordering requires fresh lowering.

When binding the plans, find the trigger port in the existing inbox
index, check its D deliveries and validate the K input mappings once.
This adds O(log(Q + 1) + D + K) work for Q scheduled deliveries and
no second delivery table.
Each attempt searches only the current external batch for the trigger.
With width W that takes O(log(W + 1)) comparisons for a nonempty
batch. A hit gathers K inputs in O(K) work using resolved positions.
The one-reader check uses the ordinary reusable population and result
buffers. After an evaluation failure, restoring derived columns from
the sorted frozen snapshot takes at most O(K log(K + 1)) work. The
runtime resets those columns to zero if no check has yet succeeded.

See the [provenance measurements](../benchmarks/provenance.md) for
shared plan, journal, activation, restore and comparison costs. The
[host control](../benchmarks/numerical-storage.md) measures independent
numerical roots with manually supplied inputs.

### Branches, evidence and durable state

A checkpoint needs the manifest, committed state and all information needed
to reconstruct pending work, unread messages and ordered evidence. Separate
these from derived indexes, unused capacity, backend code and worker
scratch. Follow the [restore requirements](execution.md#8-replay-failure-and-client-control).
A fresh backend and different private layout must produce the same next
economic decision under exact replay.

The [restore contract](restore.md) defines the durable boundary and the
invalidation and isolation checks for M2.3. On the fixed calendar, the
successful request delivery for each paid claim and the closed logical
instant determine which conditional notices remain pending. Reconstruct
the index on restore. Keep the latest authorised view and evidence intact.

M2.3 [pins the opening state](restore.md#checkpoint-format-v1) and
reconstructs fixed-calendar work by executing the prefix privately.
Reserve numerical history in bytes when a run starts. Restored siblings
share the sealed checkpoint and each owns its own additional reservation.
A new capture copies the used history into one contiguous file image.
Charge the overlap with previous checkpoints and the cost of replaying
the prefix. See the [capacity measurements](../benchmarks/checkpoints.md).

A [live branch point](restore.md#live-branches-in-m25f) pins the source
run and one sealed image. Its additional heap cost is the image plus
shared ownership metadata. The parent still holds its own history.
Each child copies the current population, the frozen input and published
result buffers at full capacity, and committed ledger and scheduler state.
It reserves new scratch and a suffix. The replay state adds one u64 to
count independent activations. Ordinary settlements need no counter.
Budget two transient workers for comparison, even on a short suffix.
[Measurements](../benchmarks/pairs.md) include a case where rebuilding
from an empty history is cheaper than copying a wide publication.

The [branch probe](../benchmarks/review.md#copying-or-sharing-balances)
compares contiguous copies with 4 KiB and 64 KiB shared chunks. Start
with private contiguous columns on writable restore. Share immutable
plans and sealed history. Sparse sibling writes can justify a paged
layout, but the first write to a shared page must be prepared before
commit. Count page tables, pinned ancestors, evidence, dense rewrites
and teardown when evaluating a full-run implementation.

## Acceptance

For each change, rerun the corresponding [baseline](../benchmarks/storage.md)
and [P09 protocol](performance.md#p09-require-evidence-for-performance-sensitive-changes).
Compare like cases at the same size, timing rules, output coverage and
worker count. Preserve diagnostics, exact economic outcomes, retry
behaviour and recipient visibility. Explain any regression and its bound
before acceptance. Keep CPU cost, allocated bytes, retained capacity,
peak memory and replay evidence visible side by side.
