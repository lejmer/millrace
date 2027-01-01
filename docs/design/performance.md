# Performance and Rust architecture

**Binding design rules** · Applies from the first prototype.

CPU cost, memory growth and allocation behaviour are part of correctness.
A change that computes the right answer by making the intended workload
infeasible is incomplete. A speedup that changes the economics is incorrect.

These rules govern implementation choices. The [axioms](axioms.md) and
[execution semantics](execution.md) govern observable behaviour. Preserve
both. The rules apply to the Rust engine, its compiler, analysis tools and
client interface. The choice of allocator, scheduler and GUI toolkit remains open.

See [numerical execution measurements](../benchmarks/computation.md) for
source-defined pricing, transform preparation, stochastic comparisons
and native batch qualification.

## Architectural boundaries

The [architecture contract](architecture.md) defines the Rust layers,
the VM and native backend boundary, and their acceptance criteria.
These responsibilities span the crates defined by
[AR08](architecture.md#ar08-rust-workspace-boundaries). Account for work
and storage across crate boundaries.

| Component | Owns | Produces |
| --- | --- | --- |
| Textual frontend | Immutable source snapshots, syntax, red views, query dependencies and diagnostic bags | Shared declarations, use mappings and editor projections |
| Semantic IR and symbols | Economic structure, expressions, premises and type representations | Inspectable program definitions |
| Analysis | Dependencies, binding resolution, type checks, value facts and proofs | Separate tables linked to definitions, uses and premises |
| Compilation and execution lowering | Pass orchestration, layout and scheduling constraints | An immutable execution plan and a mapping back to the model |
| Portable plan analysis and optimisation | Plan facts, rewrite conditions and invalidation | Verified revisions and compact origin records |
| Kernel backend | Target-specific preparation, physical layout and evaluation | Prepared kernels, scratch requirements and provisional results |
| Runtime | Per-run state, events, drivers, solver history and reusable work buffers | Atomic commits, checkpoints and replay evidence |
| Client interface | Authorised projections, commands and format versions | Language-neutral snapshots, ordered changes and diagnostics |

Measure semantic validation, optional analyses and execution lowering
separately. Charge retained side tables and dependency indexes to the
analyses that own them. Reuse requires matching revisions, selection and
premises. Keep transitive provenance reconstructible without copying the
entire upstream graph into every fact.

The compiler and analysis tools consume the same definitions. The runtime
can execute a validated plan without invoking the symbolic analyser or
loading a GUI. An experiment can share the immutable plan across runs while
each run owns its mutable state. A topology change can publish a new plan
revision at a validated boundary. Other runs retain their own revisions.

## Rules

### P01. Account for work and storage separately

For each performance-sensitive operation, identify the quantities that drive
its cost. State the expected and worst-case work, peak live memory, retained
capacity and allocation count. Include temporary copies, per-worker scratch,
queues, indexes, caches and trace buffers. Distinguish construction, first
use, steady execution and teardown.

For a sparse activation, distinguish total population $N$, active instances
$A$, affected links $E_a$ and queued events $Q$. An operation described as
constant time per entity still costs $O(N)$ if it visits every entity. State
the assumptions behind amortised bounds and account for growth spikes.

### P02. Compile once per applicable model revision

Resolve names, types, units, permissions, expression dependencies, scheduling
constraints and static assumptions before repeated evaluation. Lower repeated
work to typed operations over validated bindings. Keep the
[expression graph](expressions.md) and [assumption catalogue](assumptions.md)
available for explanation outside the numerical loop.

Evaluate dynamic guards, eligibility, time-varying inputs and access rules
when their dependencies require it. Track which revisions a cached result
depends on. Reuse an unaffected plan across parameter sweeps. Revalidate or
rebuild affected parts when a premise, binding or topology changes. Document
any case where correctness requires a global rebuild.

**Reject** per-agent parsing, symbolic simplification, string-based lookup
or graph reconstruction on every event.

### P03. Lay out data for the operations that consume it

Store large homogeneous populations in bulk. Keep frequently accessed values
close together and separate them from names, source text, GUI labels and
other rarely accessed metadata. Use dense typed indices inside a plan and
stable identities at its boundaries. Validate stale handles after deletion,
compaction, migration or replacement.

For example, a balance check across accounts can read a contiguous cash
column without touching each account's disclosure history. A matching kernel
that always reads price and quantity together may benefit from storing those
fields together. Choose the layout from the access pattern and measure it.

**Reject** designs that require a separate heap object, lock or reference
count for each ordinary entity or link. Share immutable definitions across
instances.

### P04. Keep repeated work free of avoidable allocations

A fixed-capacity workload must be able to repeat its core numerical and
event-processing operations without per-entity, per-expression or per-event
heap allocations after warm-up. Reserve bulk storage and reuse buffers for
proposals, reductions, solver trials and queue entries.

Separate required growth from temporary churn. A new population, extra
pending events or durable evidence can require more storage. Grow in
accounted batches and expose high-water marks. A single oversized batch
must not silently pin unbounded scratch capacity for the life of a service.
Measure allocation calls and bytes as well as deallocations and retained
capacity. A flat memory graph can conceal substantial allocator traffic.

### P05. Scale with the work the model actually requires

Schedule affected mechanisms and follow relevant dependencies. A sparse
event must not trigger a scan, clone, reset or serialisation of the entire
economy. Include guard discovery and invalidation in this requirement.
A market-wide auction, dense solve or global invariant may genuinely require
global work. Identify the mechanism and account for that cost explicitly.

Represent tentative effects with a bounded working set appropriate to the
update. A failed transfer must be reversible without copying every account.
Preserve the atomic commits, simultaneous dependencies, pending claims and
observation times defined in the [graph specification](graph.md).

Symbolic searches can have exponential worst cases. Expose budgets,
cancellation and incomplete coverage. Exhausting a budget cannot establish
a proof or silently remove an admissible scenario.

### P06. Dispatch at the coarsest useful boundary

Keep extension selection outside repeated scalar work. Resolve a mechanism
implementation when building the plan and group compatible instances where
their scheduling and information rules permit it. A dynamically selected
kernel can consume an entire batch.

Avoid virtual calls, boxing and synchronisation per scalar or edge when a
typed loop can do the same work. If the modelling interface requires fine
dispatch, compare it with a batched alternative on a representative workload.
Preserve the extension's declared inputs, effects and analytical limitations.

### P07. Make parallel execution reproducible

Separate independent evaluation from conflict resolution and publication.
Give workers disjoint output ranges or reusable local buffers. Bound scratch
memory as worker count grows. Avoid global locks and shared counters on
every operation. Measure serial performance before claiming parallel speedup.

Economic priority, driver identity, reduction order where significant and
solution selection must survive scheduling changes. Under exact replay,
compare committed events and values with a single-worker reference in the
declared environment. Diagnose the first divergence. Never trade away an
accounting invariant, observation boundary or discrete decision to improve
a benchmark. Other replay contracts retain their declared acceptance tests.

### P08. Keep observation independent of execution

The Rust engine runs headlessly. An external GUI must use a versioned,
language-neutral interface. Keep presentation types, rendering, network
encoding and per-frame work outside numerical kernels. A headless run
with no subscribers must skip GUI-specific work.

Expose filtered snapshots and incremental changes with sequence positions.
Bound client queues. A slow viewer can resynchronise from a consistent
snapshot. It cannot change simulation time, event ordering, random draws or
the completeness of required replay evidence.

Account separately for optional observation and mandatory audit data.
Retain required evidence or the means to reconstruct it. If durable storage
cannot keep up, apply explicit backpressure at a safe boundary or stop with
a diagnostic. Never silently lose an economic event.

### P09. Require evidence for performance-sensitive changes

A change is performance-sensitive when it alters repeated work, scheduling,
state layout, allocation, indexing, compilation, search, checkpointing or
data transfer at scale. Record the evidence below in the change description
or a linked benchmark note. This applies to direct commits on `main` too.

- **Workload and baseline.** Identify the affected operation, model, input
  sizes, activity pattern, horizon, seed or driver history and baseline
  revision. For new work, establish the first reproducible baseline.
- **Cost.** Explain scaling in CPU work, live and retained memory, allocation
  calls and bytes. State what is precomputed, shared, copied or invalidated.
- **Measurement.** Compare optimised builds under the same conditions. Give
  the command, toolchain, hardware, worker count, warm-up, repetitions and
  variation. Separate compilation and initialisation from steady-state cost.
  Report throughput or latency, peak memory and allocation behaviour for
  the affected phase. Include tail latency for latency-sensitive work.
- **Correctness.** Run the same economic workload, check invariants and verify
  the declared replay guarantee. Include failed or rejected work in the
  accounting. Explain any change in the amount of work performed.
- **Decision.** State the trade-off and the workload it serves. Investigate
  material regressions. Document any accepted regression, the evidence for
  accepting it and the bound on its impact. Do not mask a regression by
  changing model resolution, tracing obligations or numerical tolerances.

If a measurement is unavailable, name the gap and limit the claim. A
correctness-only test does not establish performance. Documentation-only
changes do not require runtime measurements.

## Workloads that expose violations

Use the relevant probes as each component becomes executable. The
[M1.5 measurements](../contributing/implementation.md#m15-verification) cover dense and
sparse fund decisions, evidence retention and selected result export.
The [M2.1 probe](../contributing/implementation.md#m21-verification) varies the depth
of a fixed calendar and the size of its due batches. The [M2.2 probe](../contributing/implementation.md#m22-verification)
holds payment count and calendar depth fixed while varying ledger size.
The [M2.2.1a storage baseline](../benchmarks/storage.md) varies claim
count, notice density, outstanding work, batch width and live runs.
The [M2.2.1b comparison](../benchmarks/compact-settlement.md) adds
shuffled notice IDs, separate opening bindings and stable ID lookups.
The [M2.2.1c comparison](../benchmarks/conditional-scheduling.md) reads
every delivered notice, times abort and retry, crosses inactive ranges
and compares a sparse heap with the hierarchical bitmap.
The [M2.2.1d comparison](../benchmarks/posting-scratch.md) consumes
every outcome and compares direct account grouping with sorting accepted
postings. Include mixed acceptance, repeated overflow and empty write sets.
The [M2.2.1e comparison](../benchmarks/numerical-storage.md) measures
repeated checks from host input gathering to joint publication. It also
varies result capacity separately from population size and worker width.
The [M2.2.1f and M2.2.1g review](../benchmarks/review.md) compares
matched outcome and notice reads, times run teardown and measures
the first and subsequent writes to shared balance pages.
The [M2.3 checkpoint probes](../benchmarks/checkpoints.md) separate
manifest preparation, capture, decoding, private prefix execution,
continuation and trace comparison. Include sealed history and reserved
append capacity in the live memory total.
The [M2.4 funding probe](../benchmarks/funding.md) varies offer count
and simultaneous demand. Include refused requests, abandoned attempts,
one loan balance per funded facility and a restart just before approval.
The [M2.5a accounting comparison](../benchmarks/accounting.md) measures
the cost of keeping principal and payment state in the same ledger.
The [M2.5b probes](../benchmarks/throughput.md) hold the calendar fixed
while varying facility activity. Measure source selection, inbox reads,
staging and reset separately and retain full drains with abort and retry.
The [M2.5c probes](../benchmarks/provenance.md) compare host input edits
with scheduled observations. Charge the join to context creation and
include recording, reconstruction and comparison of the same evidence.
The [M2.5d probes](../benchmarks/policy.md) compare notice and balance
guards with identical request streams. Include permission checks,
lowering, guard identity, wide and serial delivery, retry and recovery.
The [M2.5e probes](../benchmarks/explanation.md) compare a controlled
intervention with two standalone explanations. Measure privileged and
recipient replay separately. Hold the history fixed while varying plan
sharing and pending route count.
The [M3.1 threshold probe](../benchmarks/threshold.md) varies expression
depth, sharing and proof budget. The [M3.2a constraint probe](../benchmarks/constraints.md)
varies premise counts, includes rejected references and checks the cost
of skipping research candidates in execution validation.
The [M3.2b requirement probe](../benchmarks/requirements.md) holds the
fund and input rows fixed, varies enforcement, and checks allocations
through late rejection and corrected retry.
The [M3 exit controls](../benchmarks/m3-review.md) also measure early
rejection, proof growth, paired interventions and all four diagnostic
exports. Compare old workloads separately to identify regressions
even when a model uses none of the new checks.
The [M3 follow-up](../benchmarks/m3-followup.md) isolates the verified
kernel and overflow path, tracks source map allocations and compares
borrowed trials and sparse support search with their owned and dense
controls.
Apply the [cost contracts](storage.md) to compare shared and private
costs across revisions. The [M9 controls](../benchmarks/m9.md) cover bounded
plan transformations, the native adapter, worker counts, history restore
and distributed replay. The [M9 follow-up](../benchmarks/m9-followup.md)
adds partial edits, shared memory admission, uneven work, wide result
sets and incremental checkpoint exchange. Viewer workloads remain a
design target.

| Probe | Hold fixed | Vary | Inspect |
| --- | --- | --- | --- |
| [Frontend](frontend.md#performance-evidence) | Equivalent program, edit trace and requested results | Definition count, repeated uses, modules, errors, edit size and live revisions | First diagnostic, bytes per token and node, allocations, lookahead, parse and binding work, invalidated queries, cancellation latency and retained bytes after teardown |
| Plan transformations | Same decisions, checks, faults and evidence | Shared expressions, guards, calls, loops, pass budgets and specialisation frequency | Construction work, origin bytes, plan growth, cache reuse, kernel savings and break-even run count |
| Second backend | Same pinned plan, active rows and replay mode | Target, lane count, cold and cached preparation, live workers | Compile and load time, code size, scratch, throughput, first differing result or failure |
| Sparse settlement | One transfer, fixed affected links and queue depth | 1,000 to 1,000,000 accounts | Visits, bytes copied, allocations and latency per transfer |
| Conditional events | Claim count, clocks and balances for comparable cases | Declaration density, successful issues, pending depth and simultaneous deliveries | Validation traffic, per-run reservations, staging, retry and delivery |
| Reconciliation | Total requested value and priority rule | Batch width, distinct touched accounts and acceptance rate | Repeated sorting, sparse visits, scratch high-water mark and rollback |
| Dense revaluation | Same formula and fields per position | Population and batch size | Time and bytes per position, throughput, peak scratch |
| Repeated execution | Model, capacity and population | Number of batches after warm-up | Allocation calls, retained memory and queue growth |
| Parallel replay | Initial state, plan, drivers and workload | Worker count and task order | Commit equivalence, speedup and memory per worker |
| Experiment sweep | Same topology and expressions | Run count and changed parameters | Shared plan bytes, invalidations and per-run state |
| External viewer | Same simulation and audit contract | No viewer, live viewer, stalled viewer | Replay equivalence, queue bound and recovery cost |

For the sparse probe, a million accounts require storage proportional to
the population. A transfer between two of them should touch only the
relevant accounts, claim, indexes and scheduled effects. Instrumenting the
number of visits catches a hidden full scan even when a small benchmark
appears fast.

## Keeping the rules binding

Use the rule IDs in design decisions, tests and review notes. If a proposed
architecture cannot satisfy a rule, identify the conflict explicitly and
resolve it before treating the design as compliant. A change to a rule
requires an explicit rationale and a review of the affected workloads.
