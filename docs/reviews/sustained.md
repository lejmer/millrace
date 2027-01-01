# Can a researcher run an evolving economy?

[Original axioms](../design/axioms.md) · [Measured controls](../benchmarks/circulation.md) ·
[Delivery plan](../contributing/roadmap.md#m105-sustained-economic-simulation)

**Decision at UX1.5.** Keep the execution architecture. Prioritise M10.5
before UX1.6. Millrace already sustains feedback across thousands of
commits. A researcher still has to write economically consequential
behaviour in a second representation, choose between expensive and
incomplete evidence, and assemble the link from a trajectory to a
research question. These are release risks even with every M1–M10
demonstration passing.

## What changed our assessment

- Extending the unmodified funding job to tick 60,900 left its final
  batch at 57,720 with 19 records. Adding a one-minute self-send on
  Sample produced 61 observations and 200 records. Neither intervention
  made later wages, credit or production depend on earlier outcomes.
- The [M7 economy](../design/network.md) already derives demand, title,
  payments and consumption from a credit decision. Its hand control
  ends at tick 11. It establishes propagation within one production cycle.
- The new [cash control](../benchmarks/circulation.md) starts with one
  external delivery. A household policy change affects spending on day
  two and wages on day five. We verified each payment for ten fixed
  365-day years, refusal accounting and replay. The model fixes the
  timing of turns. It has no production, markets, credit or uncertainty.
- The market control showed that two outstanding deliveries and no
  trace can coexist with a checkpoint growing with every completed
  trade. The successful cash control cannot establish a general memory
  bound.

The design target is a researcher who can explain **why one path changed**
and decide which claims survive different assumptions. A longer trace,
an oscillating price or a particular macroeconomic pattern alone cannot
establish that.

## Findings in dependency order

The most consequential failure would be a plausible answer computed
with future information, duplicated obligations or missing evidence
(findings 3–5). Those require hard correctness checks. Start with
findings 1–2 because the independent source and timing controls are
needed to detect those failures. Finding 6 is the end-to-end test of
whether a researcher can trust the assembled system.

### 1. Economic rules cross the source boundary · M10.5a–b

The [grammar](../language/syntax.ebnf) and [mechanism rules](../language/models.md)
support one nominal trigger per mechanism, state, checks, transfers and
clock blocks. The [binding layer](../../crates/millrace-frontend/src/dynamics.rs)
maps them into actors, activation routines and proposals. In the control,
the source owns the payment rule. A numeric route in JSON determines
whether the other actor ever gets another turn. Swapping two field
indices can reverse the economic meaning of a payload while preserving
its shape. The [effect IR](../../crates/millrace-expression-ir/src/dynamics.rs)
already accommodates delayed sends, market operations and process changes.

**Decision.** Keep deployment values, data vintages, grants and actual
calendar mappings in a pinned run configuration. Let authors specify
participants, economic connections, triggers, feedback and institutional
rules through named, typed source constructs or typed library operations.
Generate the same validated scenario for each frontend. Preserve the
origin of each use when two instances share a definition. A trusted
low-level job remains a useful interchange format. A researcher should
never have to edit slot numbers to change a policy.

**Failure check.** Reorder declarations, try a wrong recipient with
the right currency, remove a grant and introduce an unobservable input.
Verify identical economics under a valid remap and located diagnostics
for invalid programs. A runtime refusal is still a valid model result.

### 2. Timing works, but recurrence has different meanings · M10.5b

[Calendar validation](../../crates/millrace-type-checker/src/dynamics.rs)
expands explicit dates into deliveries. That suits irregular calendars
but makes upfront work and pending storage depend on the date list.
A positive-delay send supports a bounded rolling schedule. Zero delay
advances a logical batch. A settlement notice depends on an actual
outcome. A process crossing depends on a numerical path. Treating all
four as a regular tick loop would change some models and make sparse
periods expensive.

**Decision.** Preserve separate semantics for civil time, elapsed time,
response to an event and continuous crossings. Use a next occurrence
cursor for regular schedules with explicit catch-up, stop and calendar
resolution rules. Charge arbitrary external date tables to pinned input
storage. Preserve committed sequence, cancellation identity and one
pending occurrence across restore. Keep the existing batch and work
limits and diagnose zero-time cycles. The spelling of recurrence belongs
in the source design review. No new syntax is implied by this review.

### 3. Completed history can dominate the live economy · M10.5c

**Closed for settled trades.** [Archive design](../design/trade-archive.md) and
[measurements](../benchmarks/trade-archive.md). The finding below records
the original full-retention baseline.

[Required retention](../design/hardening.md) successfully avoids keeping
unused inbox history. The [market trial](../../crates/millrace-markets/src/trial.rs)
advances settlement cursors and keeps past trades in the market state.
[Checkpointing](../../crates/millrace-runtime/src/dynamics/checkpoint.rs)
serializes that state with a 512 MiB payload limit. Full simulation
reports include the trades independently of trace selection. A bounded
human preview addresses display work only. Unbounded history can
eventually prevent a valid run from producing a restart image.

**Decision.** Separate live obligations, history needed by future
decisions and research evidence. Keep full archival behaviour available.
For bounded runs use stable trade IDs, indexed evidence segments or
declared replay inputs and a durable cut shared with the checkpoint.
Preserve existing references, historical queries, pending title and cash
legs, fees and audit requirements. Never silently drop records. A failed
archive write must leave a recoverable prior cut. Account separately for
the resident cost and the evidence volume, including role edits, custom
laws with genuine long memory and bursts within observation windows.

**Failure check.** Restore before fill, between fill and payment, after
archival and after a failed write. Compare the next commit and historic
evidence to a full run. Exercise missing segments and a stalled reader.
Repeat the market control at fixed open exposure and report memory slopes.

### 4. Lifecycle capacity has economic consequences · M10.5d

**Resolved for delegated participants and revolving facilities.** See
[identity and authority rules](../design/institutions.md) and
[measurements](../benchmarks/lifetimes.md). Legal owners remain pinned.
The original diagnosis below applies to fixed claims and static network roles.

[Network edits](../design/network.md) support entry, retirement and
rewiring within precompiled reserves. Stable keys and retained obligations
are important strengths. A dormant role costs space and its identity
cannot be reused after retirement. A [loan](../design/markets.md) can be
advanced once. Repayment closes that debt. A second loan needs a distinct
identity. A reusable order ticket does not solve contract turnover.

**Decision.** Support recurring origination and participant turnover
without allocating every future lifetime at preparation. Separate stable
economic identity from recyclable physical storage. Explicit capacity
limits must fail before partial publication. Keep the compiled type and
authority checks on each new instance. Preserve liability and information
rights on exit, including through replacement by a coarser subsystem.

**Failure check.** Refinance repeatedly with one open loan, retire a
counterparty during settlement and try to discharge an old debt using a
new identity. Reconcile both sides after restart. Measure cost against
simultaneously live obligations and total originations independently.

### 5. Researchers need observations with economic meaning · M10.5e

The [host](../design/host.md) provides scoped snapshots, evidence pages
and comparisons. The [CLI](../../crates/millrace-cli/src/simulation/machine.rs)
serializes retained records from the completed run and a final summary.
A JSON Lines consumer cannot recover discarded paths. Periodically
stopping a numerical integrator to sample it may itself change the path.
The [research workflow](../design/research.md) checks model claims and
dated observations on a separate credit example. That result does not
validate a prediction extracted from an arbitrary simulated economy.

**Decision.** Plan named stock snapshots, interval flows, distributions
and event counts with units, population, visibility, missing data and
revision rules. Define close-of-period ordering and distinguish a refused
request from an accepted payment. Reuse committed data and bounded
reducers. Preserve explicit numerical observation boundaries in both
arms. Provide replayable series and source-linked assumptions without
requiring unrestricted trace access. A privileged diagnostic may never
become an agent input or an empirical predictor by accident.

**Failure check.** Compare full recomputation with incremental reductions,
including a zero-activity period and late correction. Delay disclosure
across a decision. Verify invariant economic state with the same numerical
boundaries under full, slow, disconnected and absent readers.

**M10.5e resolution.** [Committed series](../design/series.md) stream
directly from successful transitions or replay a scoped window. The
[controls](../benchmarks/series.md) compare independent reconstruction,
late revisions, disconnection, entry, branch replay and economic images.
Continuous-coordinate reads remain unsupported. Contract spans and call
counts identify applicable handlers without proving clause-level causality.
Bulk clients should export once because the host replays per page.

### 6. The integrated scientific claim is still untested · M10.5f–g

The [process framework](../design/dynamics.md) already separates drivers,
laws and integration methods, including jumps and custom evolution.
The [resolution tests](../../crates/millrace/tests/network/resolution.rs)
distinguish contract compatibility from response agreement. The [M9
review](m9.md) bounds what parallel and native results establish.
Combining these capabilities on a persistent economy is the missing test.

**Decision.** Compare a baseline, credit tightening and a settlement
delay under paired driver histories. Hold the remaining mechanisms fixed.
Follow the first changed decision through production, wages, spending,
orders, inventory and debt service. Distinguish the changed input, first
different action and downstream aggregate. Recheck paths with no effect.
Require an observable falsifier and a declared holdout before making an
empirical claim. Specify aggregation, tolerances and intervention response
before comparing a detailed subsystem with an approximation.

**M10.5f–g resolution.** The [paired experiments](../benchmarks/sustained.md)
reject the fixed basket for both contrasts. The [architecture review](m105.md)
records replay, reconciliation and closure of the implementation findings.

## Architecture and coverage

| Contract | Evidence retained | Remaining acceptance test |
| --- | --- | --- |
| A01–A03, AR01–AR04 | Shared activation IR, wired network and endogenous amounts | Re-express the control by name, then derive price and output from decisions in a closed loop |
| A04, A08, AR05–AR06 | Atomic transfers, minor units and independent cash control | Daily stock-flow checks and lifetime-safe settlement under turnover |
| A05–A07 | Addressed draws, jump laws, calendars, frozen entry snapshots | Delayed information and correlated shocks through repeated decisions |
| A09–A11 | Catalogues, interventions and migration checks | A run-wide assumption inventory and paired substitution on the same economy |
| A12–A14, AR07 | Checkpoint replay, scoped host, verified finite claims | Reconstruct the path, compare evidence and test an observable claim without leaking private data |
| AR08–AR09, P01–P09 | Existing crate boundaries and reproducible release controls | Separate compile, preparation, hot execution, retained data, replay and reporting under matched loads |

Keep the frontend, typed IR, lowering, runtime, markets, evidence storage
and host in their [existing roles](../design/architecture.md#ar08-rust-workspace-boundaries).
A second simulation engine, a mandatory fixed time step and a backend
rewrite would leave the measured gaps intact. Revisit that decision
only with a counterexample or a matched performance result.
