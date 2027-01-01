# Full implementation roadmap

[Implementation status and evidence](implementation.md) · [Architecture](../design/architecture.md) ·
[Language design](../design/syntax.md) · [Framework axioms](../design/axioms.md) ·
[Performance](../design/performance.md)

**Exit demonstration verified — [M10.8 model values and interpretations](../design/interpretations.md).**

**Next — [M10.9 experimental safety](#m109-experimental-safety).**
Make [A15](../design/axioms.md#a15-experimental-safety) a condition of Edition 1.
Begin with the audit of every path from authored inputs to reported claims.

**Then — [M11 integrated release](#m11-integrated-release).**
Continue [editor qualification](../design/frontend.md#m110-editor-and-language-server-readiness)
alongside M10.9. Repeat the authoring tasks with the safety diagnostics
before the compatibility freeze.
Use the [M10.7 review](../reviews/m107.md) and [CPU qualification](../benchmarks/computation.md) in the freeze decision.
Carry forward the [M10.6 review](../reviews/m106.md), including the exact
scope of the empirical workflows. [UX1.9 participant validation](../reviews/ux19.md#participant-follow-up)
remains open.

M1–M10.8 have exit demonstrations. The [sustained simulation review](../reviews/m105.md)
records the independent checks and the six fixes. The [whole-system review](../reviews/pre-m11.md)
checks the combined architecture and records the remaining release gates.
[Edition 1](../language/README.md) defines the language target. Use the
[milestone register](implementation.md#milestones) and reviews for the
implemented scope, reproduction commands and outstanding limits.

The end-to-end target is a researcher who can author an economy, run it
headlessly, explain an outcome, generate and falsify a hypothesis, change
a mechanism, compare resolutions, and hand the study to another researcher
who can reproduce it from the recorded inputs. The visual editor, textual
frontend, generated programs and Rust API must agree on the economics.

## How to ship a step

- Work in dependency order within a milestone unless a step states a
  narrower dependency. The register gives prerequisites between milestones.
  M4 establishes the language and authoring path. Later steps extend that
  path as their execution semantics become available.
- For every new construct deliver its semantics, shared representation,
  validation, source form and emission, Rust authoring, diagnostics,
  inspection and runnable examples together where applicable. An unsupported
  feature needs a located diagnostic. Parsing a keyword alone never closes
  the feature. Retain the four [diagnostic outcomes](../design/language.md#diagnostic-outcomes).
- For each step record the merged revision, reproduction commands, an
  independently checked successful example, a failing or adversarial case,
  and outstanding limits in the implementation log. Link changes in
  ownership to [AR08](../design/architecture.md#ar08-rust-workspace-boundaries).
  Use feature branches and PRs. CI remains a separate infrastructure decision.
- Apply [P01–P09](../design/performance.md) from the first working slice.
  Measure changed phases in release builds against a matched workload.
  Account for expected and worst-case work, first and repeated use, peak
  and retained bytes, allocations and teardown. Include failed work,
  invalidation and replay. Publish the workload, toolchain, hardware,
  uncertainty and trade-offs. Preserve earlier evidence as a control.
- Close **each milestone** with an architectural review against AR01–AR09,
  A01–A16 and P01–P09. Exercise counterexamples and compare costs against
  the baseline. Rank findings by consequence, link every finding to a fix
  and rerun its acceptance check. Record any unresolved item and its
  owner before claiming completion. Research limits such as an undecidable
  predicate need explicit, tested outcomes.

## M4. Written programs and the compiler

The [M4 review](../reviews/m4.md) records the exit demonstration, measured
costs, corrections and limits. Retain the cases below as regression gates.

**Exit demonstration.** Author, check, execute, explain, emit, edit and
rerun the [complete fund program](../design/syntax.md#a-complete-research-program)
without changing Rust code. Use the existing Rust and direct IR cases as
independent entry points. Compare meaning, source identities and evidence
under the same run contract.

### M4.1. Language and representation decisions

| Step | Deliverable | Acceptance |
| --- | --- | --- |
| M4.1a | Initial [declaration and syntax draft](https://github.com/lejmer/millrace/pull/2) delivered. | Keep the distinction between promises, definitions, requested analyses and testable propositions visible in the examples. |
| M4.1b | [Edition 1 coverage matrix](../design/frontend-coverage.md) and [Bray reuse assessment](../design/frontend.md#bray-reuse-decisions), including `bray-base`. | Map every production to owners, dependencies, use IDs, errors and delivery. Distinguish direct support, desugaring, new semantics and runtime gaps. Trace subtraction, a guarded order, an algorithm, a failed requirement, an experiment and an event. |
| M4.1b.1 | Revise Edition 1 before representation design. Cover aliases, modules, nominal and opaque types, invariants, generics, units, library boundaries, native arrays and [linear systems](../language/solve.md). | Synchronise the EBNF, grammar index, examples and [matrix](../design/frontend-coverage.md). Verify rank-deficient, tall and wide answers with independent [certificates](../language/check_solutions.py). |
| M4.1c | Specify concrete interfaces for the [frontend design](../design/frontend.md), query keys, invalidation, recovery, binding and missing declarations. Cover function control flow, studies, effects, plan contracts and provenance under [AR01](../design/architecture.md#ar01-semantic-ir-execution-ir-and-runtime-state). | Diagram crate dependencies. Measure shared syntax layouts and persistent collections against compact and full-rebuild controls on deep, wide, high fan-out, edited and malformed programs. Include generic instance reuse, unit normalisation, labelled axis storage, matrix strides, transpose views, factorisation reuse and solver scratch. Include teardown. Reject cycles and mandatory program copies. |
| M4.1d | Audit the [Edition 1 grammar and semantics](../language/README.md) against the coverage matrix and prepare the compiler conformance suite. Pin the edition and map every production to acceptance, recovery and diagnostic cases. | Run `python docs/language/check.py`. Cover each production with positive and negative cases, distinguish unsupported features from invalid source and test the [four roles](../language/conformance.md#four-roles-for-one-proposition) of the same false proposition. |

### M4.2–M4.9. Implementation

Use the [frontend ownership and performance checks](../design/frontend.md)
throughout. Introduce each query with the capability it serves. The
language server and command-line clients share the same compiler results.
The first editor milestone precedes name binding and semantic diagnostics.
Test the M4.4 fund calculations with a standalone model and explicit
inputs. Add the source predicates, contracts and study declarations in
their own steps before running the complete Edition 1 program in M4.8.

| Step | Deliverable | Acceptance |
| --- | --- | --- |
| M4.2a | Extend `millrace-source` with shared immutable UTF-8 snapshots, revisions, checked spans, lazy line indexes and editor position conversions. Port the necessary shared text and slice helpers. | Round-trip byte and UTF-16 offsets across non-BMP text and CRLF. Reject stale spans, invalid boundaries and oversized offsets. Measure first lookup, repeated access and retained revisions. |
| M4.2b | Add persistent diagnostic bags and `millrace-messages`. Preserve structured evidence, codes and all four outcomes. | Merge independent bags deterministically without copying records. Distinguish separate uses. Test fallback and switching locale without reanalysis. |
| M4.2c | Immutable compilation snapshots, memoised typed queries, dependency validation and request cancellation. Start with real source and location queries. | Retain an old reader across edits. Share unchanged answers, invalidate changed reads and release abandoned revisions. Cancel one of two waiters and retry interrupted work. |
| M4.2d | Lossless green syntax and lazy typed red views over occurrences. Keep trivia, skipped text and missing tokens. | Reuse a subtree at two positions and verify distinct parents and spans. Round-trip recovered text. Measure bytes per node and allocations for one lookup. |
| M4.2e | Parser-driven on-demand lexing, recursive descent, bounded lookahead, checkpoints and error recovery in `millrace-parser`. | Run Edition 1 fixtures. Exercise lexical boundaries, nesting limits and multiple local errors. Measure rescans, buffered tokens and peak storage on malformed files. |
| M4.2f | Incremental re-lexing and subtree reparsing with safe expansion to a full parse. | Compare every edit with a cold parse including diagnostics and positions. Measure reused nodes, invalidation, latency, cancelled work and retained history. |
| M4.2g | Initial language server and editor integration. Support document synchronisation, syntax highlighting, document symbols and live syntax diagnostics. | Edit the fund in an editor. Break and restore a declaration, cancel a request, verify UTF-16 ranges, clear stale diagnostics and avoid invoking economic passes for highlighting. |
| M4.2h | Deterministic formatter shared by frontend clients. | Preserve comments, precedence and significant tokens. Check idempotence, partial recovery and versioned editor edits. |
| M4.3 | Modules, selected imports, re-exports, aliases, generic and nominal declarations, versioned dependencies, symbols, instances, direct binding and semantic lowering. Preserve source, generated and builder use identities. Add editor navigation, scope completion and binding diagnostics through the same queries. | Compile the [subtraction](../design/syntax.md#models-and-quantities) from text. Get SEK 48 and −5 for the reference inputs. Reject mixed currencies at both uses, duplicate declarations, unresolved imports and cycles. Forward references work. Reordering declarative uses preserves results. Reject export conflicts and alias cycles. Preserve one ID through public aliases. |
| M4.4 | CLI for checking, running and inspecting programs. Add constants, typed defaults, record construction, expression and Boolean operators, lazy branches, exact literals, unit algebra and the numeric [finance interface](../../stdlib/std/finance.mr). Establish canonical text emission and parity with Rust. Expose type diagnostics to the editor and stage generated file output safely. | Execute all 13 [fund rows](../fixtures/rebalance.csv) with identical adjustments, lots, shares and branches. Test price and wealth conversions, dormant faults, unauthorised reads and two roots sharing a definition. Run without editor dependencies. |
| M4.5a | Numerical domains, powers, nominal invariants, generic instantiation and reusable mathematics. Add approximate real and both exact-component and approximate-component complex values, explicit conversions, units, rounding and failures. Implement `predicate` and expression-bodied `func` with signature checks. | Run exact and approximate programs against independent results. Check component overflow, mixed-domain conversion, complex equality and invalid ordering. Check named and positional arguments, defaults and repeated calls without unconditional inlining. |
| M4.5b | Native vectors and matrices, orientations, axis patterns, transpose, indexing, element-wise operators, contraction and dynamic shape checks. | Execute the [portfolio](../language/examples/portfolio.mr) and variance controls. Reject a reversed axis, invalid broadcast and wrong dynamic extent. Measure allocations, views and contraction order. |
| M4.5c | Implement `\`, `rank` and `inverse` under [S6–S9](../language/solve.md). Preserve method, rank and residual evidence. | Check [linear system oracles](../language/conformance.md#linear-system-oracles), including complex adjoints, threshold ties and failure before publication. Compare exact and approximate results, scratch and repeated right-hand sides. |
| M4.6 | Procedural `func` bodies, immutable and mutable locals, control flow, sequences, higher-order calls, returns, purity and bounded resource use. Lower typed control flow into portable execution operations and verified VM code. | Compare expression and block implementations where equivalent, a sequential variance recurrence and a higher-order integrator against scalar references. Reject hidden reads, random draws, I/O and economic writes. Exercise divergent lanes, recursion policy, work limits, scratch reuse and failure attribution. |
| M4.7 | Premise categories, binding provenance, reusable predicates, guarded and static requirements, postconditions, `result`, proof reuse and invalidation. Support model, function and result contracts. Integrate invariant proofs and failures across all constructor and external boundaries. Publish contract diagnostics against the current document revision. | Reproduce [all diagnostic cases](implementation.md#m3-diagnostic-acceptance-cases). Reject fixed 130%, abort dynamic 130% without publication, preserve a valid sibling output, fail an unproved static condition and catch a false postcondition before any commit. |
| M4.8 | Scenarios, study declarations and CLI operations for experiments, queries, hypotheses and explanations. Implement the fund's domains, filters, paired scopes, evidence requests, minimal supports, proof request and counterexample search on the supported fragment. | Run all four studies in the [fund program](../language/examples/rebalancing.mr). Derive the guarded divisor 480, recover both minimal supports, lose one buy lot at 0.4%, falsify strict share reduction at 0.5%. Reject conflicting interventions. Distinguish an empty domain, an open proof and a valid negative result. |
| M4.9 | Generated program emission, stable identities across edits, cross-module incremental analysis, versioned packages, content digests and exclusive package publication, source-level explanations, CLI help and diagnostics. Establish the plan analysis and rewrite verification path. | Reparse a generated study and compare bindings, guards, roles and explanations. Edit only venue access and preserve the adjustment. Check incremental versus cold builds and a fused or split calculation with conflicting faults. Revalidate a proposed plan finding after changing wealth. |

## M5. Time, information and stochastic dynamics

Delivered in the [M5 implementation log](implementation.md#m5-implementation-log).
See [dynamic runs](../design/dynamics.md) for executable examples and
[the architecture review](../reviews/m5.md) for the numerical and storage limits.

**Exit demonstration.** Replace the scheduled funding approximation with
a continuous crossing. Replay the decision after a retry, an interval
refinement and a checkpoint with an outstanding request.

| Step | Deliverable | Acceptance |
| --- | --- | --- |
| M5.1 | General state ownership, mechanism interfaces, typed signals, requests, events and inboxes. Define observation sources, access policies, delivery, absence, validity intervals and data revisions. | Author C7 in text and Rust. A privileged observer sees settlement while the policy waits for disclosure. Reject a dormant unauthorised read. A duplicate delivery cannot duplicate payment. |
| M5.2 | Dynamic queue and cancellation, calendars, recurring deadlines, time bases, clock mappings and logical batches. Implement hold, sample, accumulate and joint evolution across clocks. | Reverse input order and preserve priority. Vary equal-time ordering explicitly to get shortfalls of SEK 0 and 40. Drain due zero-delay work at the horizon, diagnose infinite same-time feedback and preserve the last commit. |
| M5.3 | Continuous evolution, integration error control, event localisation, simultaneous crossings, invalidated predictions and rollback. | Reproduce one funding offer at 15:58 under extra integration splits. Vary latency and check order to reproduce the [funding cases](../design/execution.md#9-minimum-conformance-checks). A rejected trial issues no offer. |
| M5.4 | Named drivers, versioned laws, independence, dependence and common shocks. Specify stream identity, draw consumption, coupling and random sampling APIs. | Two consumers share one identified draw. Equal laws alone do not share draws. An unresolved driver blocks only affected runs. Restore and retry without drawing a different past. |
| M5.5 | Process and integrator interfaces with explicit integral interpretation, path history, jump measures, refinement and coupling capabilities. Support Itô and Stratonovich dynamics, general Lévy drivers including infinite activity, and user-defined evolution without requiring semimartingale or Markov structure. Include Brownian refinement, hazard accumulation and event-driven changes of intensity. Include declared numerical approximations, tolerances and convergence evidence. | Reject incompatible methods before running. Check a Brownian control, a pure-jump process, a history-dependent custom law, conditional split laws and preserved parent increments. Change intensity before arrival and retire stale predictions. Distinguish exact replay from numerical and distributional agreement. |
| M5.6 | Extend manifests and durable checkpoints to moving clocks, pending events, drivers, solver history and observations. Add stochastic sweeps and explicitly coupled interventions. | Resume in another process either side of a crossing. Approve an outstanding loan once. Vary step refinement, rejection and checkpoint frequency. Compare to uninterrupted controls and quantify numerical error separately from sampling uncertainty. |

## M6. Markets, contracts and accounting

Delivered in the [M6 implementation log](implementation.md#m6-implementation-log).

**Exit demonstration.** Follow the original fund's order from decision
through price formation, allocation, transfer of title, settlement,
disclosure and subsequent balance-sheet effects.

| Step | Deliverable | Acceptance |
| --- | --- | --- |
| M6.1 | General ledgers, instruments, resources, ownership, cash, inventory, obligations and contractual state machines. Validate opaque account issuance and use against the pinned provider. Add issuance, retirement, revaluation, interest, partial repayments, defaults and recovery. | Reconcile every commit, including a loan and its reciprocal debt. Reject inconsistent postings atomically. Distinguish a valid default or refusal from engine failure. |
| M6.2 | Library mechanisms for tick and lot rules, sessions, order books, admission, amendments, cancellations, priority, partial fills and trading costs. | Match a hand-worked order sequence. Reverse simultaneous cancellation and execution input order. The venue rule alone decides the fill. Reject an independent price producer for the same endogenous trade. |
| M6.3 | Explicit joint problems with unknowns, equations, inequalities, domains, solution selection, convergence, budgets and fallback policy. Add market clearing and competing allocations. | Find the [clearing solution](../design/execution.md#4-simultaneous-equations-and-competing-requests) of (97, 6) or report solver failure. Exercise multiple and absent solutions. Never publish an oscillating trial or let iteration order choose a winner. |
| M6.4 | Clearing obligations, netting, collateral, delayed settlement, funding responses and notifications across institutions. Implement dated currency conversion, multipliers and discrete increments. | Distinguish request, fill, receivable, posted cash and report. Trigger a funding shortfall through a settlement delay. Restore mid-contract. Preserve one transfer per claim and reject an incompatible quote direction. |

## M6.5. Preparing for composition

The [seven changes](implementation.md#m65-implementation-log) cover
stable economic and stochastic identity, contract continuity, compact
delivery and trace storage, observation-driven retention, joint equation
units, integration groups and a [review](../reviews/m65.md) with release
measurements. These contracts apply to M7. Its migration rules must
preserve the designated keys and outstanding obligations. A replacement
that needs history outside a retained window requires an explicit source
for the missing data or must fail before publication.

## M7. Interconnected economies and resolution

The [M7 review](../reviews/m7.md) records the exit checks, supported
[network contracts](../design/network.md) and [costs](../benchmarks/m7.md).

**Exit demonstration.** Execute an economy of households, firms, lenders,
funds and venues. Trace a liquidity shock through credit, orders,
inventories, payments and aggregate outcomes.

| Step | Deliverable | Acceptance |
| --- | --- | --- |
| M7.1 | Recursive subsystems, reusable definitions, populations, boundary ports, parallel links, multiplicity, reduction and typed conversions. Support multiple roles for one economic entity. | Collapse and expand a subsystem. Recover the exact original endpoints and independent ledgers. Fan-out of a report cannot split or multiply a payment. |
| M7.2 | Dynamic entry, exit, rewiring, stable non-recycled identities and effective intervals. Maintain sparse indexes and incrementally invalidate dependencies at committed boundaries. | Retire and replace a participant. Preserve historical links and pending obligations. Hold affected links fixed while scaling the total population and measure visits, memory and update costs. |
| M7.3 | Composable production, consumption, labour, credit, contracts, trading and policy mechanisms. Distinguish exogenous inputs, replayed series and aggregate approximations from endogenous outcomes. | Close a small stock-flow example by hand. Reconcile imports, exports and intentional creation or destruction. Derive the aggregate response from explicit policies and locate the first causal intervention difference. |
| M7.4 | Substitute detailed, deterministic and stochastic subsystems through declared external contracts. Support live resolution changes and migration of checkpoints, clocks, claims, drivers and queued work. | Reject incompatible information, accounting or timing contracts. Transfer every obligation exactly once. Compare baseline and intervention distributions under declared aggregation maps, horizons and tolerances. Report interface compatibility and statistical evidence separately. |

## M8. Research, inference and hypothesis discovery

[Implemented scope](../design/research.md) · [Review](../reviews/m8.md) ·
[Release measurements](../benchmarks/m8.md) · [Review follow-up](implementation.md#m8-review-follow-up)

**Exit demonstration.** Generate a testable claim from a mechanism,
explain its assumptions, seek a counterexample, and evaluate an observable
prediction on a held-out data vintage. Preserve failed searches as evidence.

| Step | Deliverable | Acceptance |
| --- | --- | --- |
| M8.1 | One searchable catalogue for premises in code and external data, defaults, alternatives, revision precedence, selectors, rationale, units, calibration, evidence and visibility. Resolve scope by entity, time and information set. | Enumerate a run's assumptions without reading Rust. Reject overlaps with both origins. Recover old effective rules and vintages after edits. Prevent access to revised or privileged information before availability. |
| M8.2 | Generalise consistency, entailment, symbolic rewriting, definedness, domains and support search. Add explicit solver capabilities, budgets, cancellation, resumable frontiers, proof dependencies and independently checked witnesses. | Separate contradictory backgrounds, unreachable guards, unknowns, refutations and proofs. Match exhaustive small cases, check every deletion, cross the current candidate mask limit and resume without losing cases. Revalidate claims suggested by specialised plans. |
| M8.3 | Sensitivity, differentiation, finite interventions, discontinuities, pathwise and distributional questions. Track solver and arithmetic assumptions in derivations. | Differentiate a shared `x * x` to `2 * x`. Recover one-sided slopes for the shortfall kink, finite lot effects and the distinction between the derivative of an indicator's mean and its pathwise derivative. |
| M8.4 | Multi-arm, multi-step interventions on mechanisms, rules, inputs and assumptions. Declare held values, shared drivers, adaptive responses and coupled changes. Extend evidence to complete trajectories and point-in-time comparisons. | Compare a moved deadline with frozen policy, then allow adaptation. Reject inconsistent holds and report all changes. Locate the first divergent event. Recompute affected work without overwriting the baseline. |
| M8.5 | Numerical integration, estimation, calibration, constrained optimisation and Monte Carlo libraries. Version data adapters, missing-value policies, solver settings, uncertainty and diagnostics. | Recover known quantities on synthetic data, compare against closed-form controls and a second implementation, expose non-identifiability and failed fits, and reproduce uncertainty from pinned data and draws. |
| M8.6 | Generate candidate mechanisms, propositions, proxies and studies from semantic structure and lower-level hints. Rank, deduplicate, bound and resume open-ended exploration. Emit editable source and record rejected alternatives. | Produce a falsifiable prediction with population, horizon, observable inputs, assumptions and refutation criteria. Reparse and reproduce it. Inaccessible predictors stay labelled as simulation findings. Dependency alone establishes no causal claim. |
| M8.7 | Empirical testing with information-time joins, holdouts, benchmarks, search-aware validation and a complete research manifest. Separate mechanism evidence from claims about tradability. | Detect a deliberately leaked future observation. Compare with a null control, include negative results and account for selection. Any trading claim must include costs, execution, risk and benchmark evidence under [A14](../design/axioms.md#a14-falsifiability). |

## M9. Optimisation, parallelism and native execution

**Exit demonstration.** Execute the same validated study with the reference
evaluator where supported, the serial VM, a second backend and parallel
workers. Publish preparation costs, throughput, memory and replay evidence.

| Step | Deliverable | Acceptance |
| --- | --- | --- |
| M9.1 | Extend the M4 plan passes with guarded folding, common work elimination, specialisation, loop analysis, invariant motion, fusion, liveness and vectorisation decisions. Bound cache retention and transformation growth. | Compare before and after each pass on inactive overflow, cancellation, competing faults, rounding and divergent loops. Recover multiple origins in both directions. Report optimisation cost, break-even reuse and incremental invalidation. |
| M9.2 | Bulk storage, active sets, bounded scratch, partitioned workers and one compute budget across studies, systems and data. Maintain deterministic reductions, conflict resolution and publication. | Vary worker count, partition order, population, sparsity, batch width and live runs. Preserve serial decisions and commitments under the specified replay mode. Reproduce the million-row control and report load imbalance and tail cost. |
| M9.3 | Profile the VM and implement a native kernel adapter against [AR04](../design/architecture.md#ar04-a-replaceable-kernel-backend). Choose the toolchain and JIT or ahead-of-time delivery using measured workloads. Preserve the portable VM. | Feed both backends the same portable plan. Reject incompatible targets before execution. Compare first failure, replay, scratch, cold compilation, cached preparation and steady execution. Restore without depending on private code or register layouts. |
| M9.4 | Coordinate distributed partitions and experiment workers with explicit causality, safe horizons, retry, cancellation, resource limits and consistent checkpoints. | Introduce a late dependency, worker loss, duplicate messages and restart. Recompute or discard invalid speculative work. Publish each economic effect once. Compare to the single-worker trace and report communication and recovery costs. |

Target-specific implementations such as LLVM, Cranelift, GPU or WebAssembly
are choices to evaluate under the backend contract. The milestone requires
a working native alternative. It does not prescribe every possible target.

[Implemented scope](../design/scaling.md) · [Review](../reviews/m9.md) ·
[Release measurements](../benchmarks/m9.md) · [Exit commands](implementation.md#m9-implementation-log)

## M10. Simulation host, tooling and visual authoring

[Implementation](implementation.md#m10-implementation-log) · [Host protocol](../design/host.md) ·
[Architecture review](../reviews/m10.md) · [Measurements](../benchmarks/m10.md)

**Exit demonstration.** A non-Rust client can inspect, control and explain a
headless run, disconnect, resume and edit the model through the same public
contracts. A run with no client produces the same economic history.

| Step | Deliverable | Acceptance |
| --- | --- | --- |
| M10.1 | Versioned language-neutral host protocol, authenticated sessions, authorisation and revocation. Expose hierarchy, ports, catalogue, manifest, checkpoints, typed diagnostics, explanations and study comparisons. | A separate client reads a permitted projection and traces an order to its premises. Reject session swaps, stale revisions, participant access to restricted research and revoked grants before disclosure. |
| M10.2 | Snapshot plus sequenced changes, scoped cursors, gap detection, reconnect, bounded queues and audit backpressure. Support pause, step, resume, branch and effective-time interventions. | Stall, disconnect and reconnect a client with pending events. Detect missing deltas, distinguish idle time and resume consistently. Reject stale commands. Record every accepted outcome-changing command and preserve required audit evidence. |
| M10.3 | CLI and external client libraries for building, running, inspecting, comparing and exporting studies. Provide Python integration and extend the M4 language server with host-backed study inspection and navigation across historical revisions. | Run a study from another process, inspect all diagnostic outcomes, edit one declaration and resolve the new and historical use sites. No parser or UI dependency enters a numerical kernel. |
| M10.4 | Visual authoring, graph inspection, timeline playback, result comparison and debugging through the host. Connect edits and generated hypotheses to the same semantic representation. | Round-trip Rust, text, generated and visual definitions. Regroup a graph, edit the venue guard, replay a divergence, and recover the same model identities and authorised evidence. Vary playback speed without changing simulated time or economic outcomes. |

## M10.5. Sustained economic simulation

[Gap analysis](../reviews/sustained.md) · [Executable controls](../benchmarks/circulation.md) ·
[Accepted language and IR design](../design/economies/README.md) ·
[Implementation status](implementation.md#m105-sustained-economic-simulation)

**Exit demonstration 1 — production and credit.** From a clean checkout, a researcher writes,
checks and runs a multi-sector economy through the public text frontend.
Vary the horizon from one day to ten years without editing a list of
events. A pinned run configuration supplies identities, grants, calendars,
data, numerical policies and randomness. Source and typed libraries
express the economic decisions and connections. No hand-coded IR,
numeric route wiring or external loop is required of the researcher.

Households supply labour, receive wages, spend and save. Firms hire,
produce, manage inventory and seek funding. Lenders originate and
service debt. Venues match orders and settle them with a delay.
A public sector collects taxes and pays transfers under declared rules.
Decisions use information available to each actor. External drivers,
including a shared jump shock, have explicit boundaries. Price,
employment, output, arrears and defaults are measured outcomes.
Do not require a cycle, a crisis or a particular sign of response.

**Exit demonstration 2 — stock market.** Use the same language, IR and
runtime for a full trading day with 100,000 heterogeneous clients,
scheduled institutional rebalancing, tactical and inventory-sensitive
roles, shared resources and a matching venue. Compare small hand controls
with the [market program](../design/economies/market.mr). Vary population
and activity independently. Order timing and marks must be able to
depend on intraday clocks, individual equity, risk and visible history.
Distinguish opportunities, submissions, refusals, fills, settlement
and publication. Compare a timing or participation intervention with
shared innovations, including a no-order outcome. Keep numerical and
distributional evidence separate from exact replay.

| Step | Deliverable | Acceptance |
| --- | --- | --- |
| Design before M10.5a | [Accepted syntax, semantics, service contracts and IR](../design/economies/README.md) with three draft programs. | Check the EBNF overlay, review both workloads and validate the hand calculations before promoting syntax. |
| M10.5a | [Singleton actors and roles](../language/models.md#m7-singleton-actors) shipped in a1. [Handlers, links and starts](../language/models.md#m8-handlers-and-links) shipped in a2. [Tabular datasets](../design/datasets.md) and [fixed populations](../language/models.md#m9-fixed-populations) shipped through a3. Named, typed composition of participants, accounts, connections and policies. Specify the source and configuration boundary, semantics and EBNF. Lower to the shared plan and retain use sites. | Reproduce both [cash paths](../benchmarks/circulation.md) and the refusal case without authored slot indices. Remap declarations and reject inaccessible reads, invalid grants, wrong recipients and units. |
| M10.5b | [Occurrence clocks](../language/models.md#m10-occurrence-clocks) shipped in b1–b2. The runtime combines elapsed and civil recurrence, conditional intensities, marks and process crossings with causal feedback. [Compare scalar and grouped scheduling](../benchmarks/clocks.md). | Run with a bounded regular schedule, leap days, clock gaps and folds, cancellation, simultaneous events and zero-delay cycles. Compare explicit short calendars. Restore with an occurrence pending. |
| M10.5b3 | [Function sampling](../language/functions.md#f6-innovation-bindings) shipped with named primitive inputs and source library distributions. | Reject invalid bindings and overrides. Compare explicit calls, component reordering, guard failures, shared draws and [checkpoint replay](../benchmarks/sampling.md). |
| M10.5c | [Trade archives](../design/trade-archive.md) shipped with stable IDs, bounded restart state and [recovery measurements](../benchmarks/trade-archive.md). | At fixed outstanding exposure, measure growth with completed trades, including the [market control](../benchmarks/circulation.md). Compare full and bounded evidence, fail an archive write and recover without losing or duplicating a transaction. |
| M10.5d | [Institutional services and lifetimes](../design/institutions.md) shipped with [turnover measurements](../benchmarks/lifetimes.md), production, exchange, public flows and debt service. | Reconcile every commit and independently close daily stocks and flows by unit. Exercise scarcity, default, recovery, new lending and exit while an obligation is pending. Vary turnover separately from live population. |
| M10.5e | [Committed series](../design/series.md), distributions and interval aggregates shipped in the CLI and host with scoped contract and revision evidence. See [measurements](../benchmarks/series.md). | Reproduce period results from full records. Test missing and revised observations, unchanged numerical boundaries, bounded consumers, replay and denied access. Export a period series without materialising a complete trace. |
| M10.5f | [Both written economies, interventions and a replaceable household](../benchmarks/sustained.md) shipped. | Run deterministic controls and paired stochastic replications. Trace credit tightening and settlement delay separately through actors and aggregates. Compare a detailed and approximate sector under both interventions. Publish uncertainty, no-effect cases, a counterexample and limits of inference. |
| M10.5g | [Architecture review](../reviews/m105.md) complete. All six findings closed. | Repeat the exit from source and a mid-obligation checkpoint. Reconcile accounts, reproduce the first divergence, verify scoped replay and close all findings under AR01–AR09, A01–A14 and P01–P09. |

**Cost and correctness gates apply from the first step.** Compare 1, 10
and 100 years of the fixed-size control, a ten-year production run and
the trading-day workload.
Vary active population, active fraction, outstanding contracts, history
and output rate independently. With fixed live state, bounded lookback
and compact evidence, resident storage and restart cost must not scale
with completed periods. Account separately for declared historical
dependencies, pinned input data and external archives. Verify sparse
work against active events, avoid kernel work on idle ticks and measure
simultaneous bursts. Record cold and reused compilation, allocations,
VM and runtime memory, throughput, checkpoint size, restore latency and
teardown under [P09](../design/performance.md#p09-require-evidence-for-performance-sensitive-changes).
Keep numerical tolerances, obligations and economic inputs matched.

## UX1. Toolchain experience and output

Use one command at a time to establish the common conventions. The first
evaluation point is [study](../design/cli.md) after UX1.3. Keep the existing
interfaces of other commands until their respective reviews.

| Step | Deliverable | Acceptance |
| --- | --- | --- |
| UX1.1 | Define the CLI output contract and the tasks to evaluate. | Specify channels, progress, layout, colour, verbosity, precision, machine versions and failure behaviour. |
| UX1.2 | Implement shared presentation and progress infrastructure. | Real work drives localised phase lines and throttled counts. Structured diagnostics, terminal settings and result streams coexist. |
| UX1.3 | Apply it to `study` and pause for evaluation. | Exercise an intervention, refutation, derivation and resumed support search. Check narrow terminals, scripts, large domains and incomplete results. |
| UX1.4 | Apply the reviewed conventions to `check`, `run`, `eval` and `inspect`. | Relate an error or numerical result to source, units and solve evidence. |
| UX1.5 | Explain simulation activity, time and identity. | Distinguish generated deliveries from inputs, follow a fill to settlement and verify checkpoint replay. |
| UX1.6 | [Research and comparison reports complete](../reviews/ux16.md). | On the sustained economy, distinguish the intervention, first changed decision and aggregate response. Identify assumptions and limits of a statistical claim. |
| UX1.7 | [Command help and navigation complete](../design/cli.md#help-and-navigation). | Preserve source, package and private protocol streams. Find the next action without decoding Rust debug values. |
| UX1.8 | [Editor and CLI workflows complete](../design/host.md#study-editor). | Follow a question from authoring to execution, explanation and comparison in both clients with the same authority and evidence. |
| UX1.9 | [Six review fixes verified](../reviews/ux19.md#follow-up-verification). Repeat the tasks with participants. | Record confusion, time to answers and mistakes on funding, market and economy cases. Check accessibility, localisation, versioned scripts, permissions, replay and bounded rendering under slow consumers. |

## M10.6. Empirical data and hybrid modelling

**[Exit demonstration verified](../reviews/m106.md).** [Detailed plan and acceptance
cases](../design/empirical-data.md) · [M10.6a design decisions](../design/empirical-language.md) ·
[Research controls](../design/research.md) ·
[Process contract](../design/dynamics.md#processes-and-stochastic-contract)

**Exit demonstration.** A researcher starts from historical quotes, an
option chain, a rate curve and corporate actions. From written Millrace
they estimate a historical model, calibrate a pricing model, simulate
conditional paths, price held-out contracts and test a separate forecast.
They can replace one observed input with a simulated one while the other
inputs keep their own clocks. A second researcher can reproduce a finding
and a counterexample offline from pinned inputs and explain each read.

Keep the [existing output formats](../design/datasets.md) and M8 examples as
controls. Data sources bind in studies. Models consume typed information
without file paths or reader calls. The following steps are in delivery
order. Each row may span several PRs. Apply the [delivery rules](#how-to-ship-a-step)
and the [cost checks](../design/empirical-data.md#cost-and-replay) throughout.

| Step | Deliverable | Acceptance |
| --- | --- | --- |
| M10.6a | [Language and reference cases](../design/empirical-data.md#language-and-reference-cases). Specify dataset schemas, bindings, temporal queries and the estimation, calibration, simulation and validation workflow. | Check draft grammar, IR mappings, worked answers and negative programs before adopting syntax. Pin numerical and resource budgets. |
| M10.6b | Typed, immutable input snapshots and shared binding through the compiler, Rust API and written language. | Run a one-asset study from memory. Trace the selected row to the model port. Reject incompatible currency, entity, schema and access. |
| M10.6c | [Parquet and CSV readers](../design/empirical-data.md#readers-and-query-plans), provider interface and bounded physical plans. | Match the memory control and an independent reader. Demonstrate projection, pruning, streaming, round trips and safe failure on malformed files. |
| M10.6d | [Point-in-time access](../design/empirical-data.md#what-a-model-can-know). Snapshots, event streams, as-of lookups, windows, cross-sections and panels. | Reproduce M8 vintage joins. Pass publication, revision, tie, staleness and missing-data controls. Future-only edits leave earlier decisions unchanged. |
| M10.6e | [Hybrid execution](../design/empirical-data.md#hybrid-execution). Observed, simulated and derived inputs with independent bindings, clocks and restart state. | Run historical, mixed and simulated continuations. Replace a single source, resume across the boundary and reproduce the first divergence. |
| M10.6f | [Research samples](../design/empirical-data.md#research-samples). Point-in-time transformations and separate estimation, calibration, validation and final test selections. | Reproduce sample membership, exclusions and vintages. Detect leakage through transforms, revised data, overlapping labels and model selection. |
| M10.6g | [Estimation](../design/empirical-data.md#estimation). Fit historical dynamics, quantify uncertainty and bind reusable fitted parameters. | Recover known parameters under a declared sampling design. Cross-check an independent fit. Diagnose weak identification, bad domains and incomplete fits. |
| M10.6h | [Calibration](../design/empirical-data.md#calibration). Fit constrained multi-parameter pricing models under explicit measures. | Reprice an independently constructed surface. Compare residuals and sensitivities. Expose ambiguous and failed fits and reject accidental measure mixing. |
| M10.6i | [Simulation and validation](../design/empirical-data.md#simulation-and-validation). Conditional paths, uncertainty propagation, paired alternatives, out-of-sample evaluation and falsification. | Compare analytic and independent controls, including a jump law. Distinguish pricing error from forecast error. Reproduce a negative finding. |
| M10.6j | [Toolchain and exchange](../design/empirical-data.md#toolchain-and-exchange). Author, inspect, explain, export, package and replay the same study across clients. | Trace a price back to its permitted observations and fit. Test redaction, cancellation, offline resolution and a changed dependency. |
| M10.6k | [Asset-pricing reference project](../design/empirical-data.md#reference-project). Publish the modular example, reproducible inputs, tutorial and evidence. | Run the entire workflow from source without external modelling glue. Repeat it with another input format and a simulated source. Verify the alternative and counterexample. |
| M10.6l | [Qualification and architectural review](../design/empirical-data.md#qualification-and-review). Evaluate correctness, cost, failure and ownership across the integrated system. | Reconstruct the study independently, check resource bounds and review against A01–A14, AR01–AR09 and P01–P09. Fix and retest every finding before closure. |

## M10.7. Mathematical computation and numerical execution

[Design and verification contract](../design/computation.md) ·
[Exit review and independent controls](../reviews/m107.md) ·
[Written examples](../../examples/numerics/README.md).

| Slice | Capability | Exit check |
| --- | --- | --- |
| a | Separate mathematical targets, representations, evidence and method policy | Refuse incompatible assumptions, budgets and unrequested fallback |
| b | Reusable plans derived from checked procedures | Vary parameters without rebuilding, invalidate dependent work, retain sites and guards |
| c | Forward and reverse AD and bounded checkpoint replay | Compare with independent derivatives, reject unsafe differentiation |
| d | Optimisation and root finding | Recover known parameters and expose boundary, rank, budget and bracket failures |
| e | Integration, quadrature, Fourier methods and low-dimensional PDEs | Compare against closed forms, vary mesh and cutoff independently |
| f | Shared stochastic paths and variance reduction | Count advances and independent units, replay matched innovations and verify estimator error |
| g | Noise-aware calibration | Grow coupled samples incrementally, separate fresh verification, reject unresolved fits |
| h | LLVM CPU compilation and SIMD | Compare compiled batches with VM including tails, invalid inputs and compilation cost |
| i | User-defined laws, measures, payoffs and objectives | Change written functions without changing a Rust dispatch table |
| j | North in source | Fit the protected chain, compare held-out prices and simulation with independent controls |
| k | Janiform-scale benchmark and architectural review | Measure cold and warm work, memory and replay, resolve review findings |

## M10.8. Model computations and probability

[Decisions](../design/interpretations.md) and [review](../reviews/m108.md).

| Slice | Capability | Exit check |
| --- | --- | --- |
| a | Model signatures, projection, binding and demand | Partially apply an instance and preserve the identities of joint outputs |
| b | Sampled models | Match shared coordinates, replay and scheduler occurrences |
| c | Typed operation mappings | Specialize an authored dual algebra with no rule for an unused operation |
| d | Exact measures and statistical evidence | Enumerate the dependent pair, compare rational masses and replay estimates |
| e | Affine Gaussian interpretation | Distinguish shared and independent spreads and reject a random denominator |
| f | General compiler performance | Match the guarded VM and native paths and specialize record callbacks without per-price allocation |

## M10.9. Experimental safety

**Edition 1 requirement.** Deliver the complete
[experimental safety design](../design/experimental-safety.md) for all
Edition 1 constructs, standard library operations, authoring paths,
providers, backends and result formats. Earlier milestones supply controls
and known limits. Reopen any implementation that loses a guarantee.
Neither a warning, blanket rejection of valid programs nor an unsupported
diagnostic for a required feature satisfies the milestone.

Work in dependency order. Each step includes the corresponding language
rules, authoring and inspection, implementation, adversarial tests and
cost evidence. Keep the existing four diagnostic outcomes. Record the
verified scope and remaining work in the [register](implementation.md#milestones).

| Step | Deliverable | Acceptance |
| --- | --- | --- |
| M10.9a | [Whole-language audit](../design/experimental-safety.md#audit-and-scope) and safety specification | Trace every ES01–ES07 requirement across all entry points. Reproduce each gap, assign a fix and establish both positive and negative controls. |
| M10.9b | [Shared analysis and enforcement](../design/experimental-safety.md#compiler-and-runtime) | Preserve identity, scope, guards, dependency evidence and remaining checks through composition, both lowerings, caching and execution. Compare equivalent text, Rust, visual and generated programs. |
| M10.9c | [ES01 information safety](../design/experimental-safety.md#es01-information-safety) | Reject future, revised, privileged, indirect and fitted-data leakage. Perturb inaccessible history and check that authorised decisions remain unchanged. |
| M10.9d | [ES02 assumptions and trust](../design/experimental-safety.md#es02-assumption-safety) | Enforce requirements in their actual scope. Reject stale, circular and contradictory evidence. Trace every external premise through a library, replacement and exported finding. |
| M10.9e | [ES03 experimental isolation](../design/experimental-safety.md#es03-experimental-isolation) | Verify declared differences, shared drivers, observer rights and initial conditions before comparing arms. Reconcile simultaneous effects and roll back a failed batch. |
| M10.9f | [ES04 statistical validity](../design/experimental-safety.md#es04-statistical-validity) | Enforce partition, horizon, dependence, search, stopping and holdout rules across sessions. Independently reproduce a valid adaptive study and detect concealed reuse. |
| M10.9g | [ES05 numerical safety](../design/experimental-safety.md#es05-numerical-safety) | Propagate method prerequisites and error through downstream claims. Test rank, convergence, identification, discretisation, stochastic laws and decisions near thresholds against independent answers. |
| M10.9h | [ES06 evidential soundness](../design/experimental-safety.md#es06-evidential-soundness) | Check claim scope and evidence independently. Distinguish invalid studies, negative results, empty populations and incomplete searches. Reject unjustified promotion to proof, confirmation or causation. |
| M10.9i | [ES07 reproducibility](../design/experimental-safety.md#es07-reproducibility) | Rebuild from a sealed bundle, resume under a different worker schedule, locate a changed input and reproduce a failed check without reusing protected evidence. |
| M10.9j | [Cross-system conformance](../design/experimental-safety.md#adversarial-conformance) | Run the complete mutation suite against every supported route, including external operations, both editors, remote clients and reimported tables. Verify diagnostic locations, authorised explanations and atomic publication. |
| M10.9k | [Performance qualification](../design/experimental-safety.md#performance-qualification) | Meet P01–P09 with matched release measurements of compiler, VM, engine, storage and clients. Verify incremental invalidation, bounded memory, replay and failure costs. |
| M10.9l | [Independent reconstruction and architecture review](../design/experimental-safety.md#release-decision) | Reconstruct the end-to-end controls, close every audit and review finding with a regression test, and publish the requirement-to-evidence matrix. Block M11.1 until it passes. |

**Exit demonstration.** An independent researcher reproduces a paired
Sundvik intervention and a historical forecast from pinned inputs,
challenges an assumption, detects a contaminated fit and recovers a valid
negative finding. They can identify what was proved, checked, estimated,
trusted and left open without inspecting compiler code.

## M11. Integrated release

Before freezing interfaces, review Edition 1 readiness against the
specification and real research projects. Include M10.6 through M10.9 evidence for
expressiveness, scientific correctness, architecture, cost and usability.
M11.0 may proceed in parallel. Require M10.9l before M11.1. Repeat the
safety suite under M11.2 fault injection and on the M11.3 distribution,
including offline installation and migration. A regression blocks release.
Resolve the remaining feature decisions and repeat participant tasks.

**Exit demonstration.** Reproduce the complete research workflow on a clean
installation using only the published distribution, examples and supported
interfaces. This milestone verifies integration across the preceding work.

| Step | Deliverable | Acceptance |
| --- | --- | --- |
| M11.0 | [Qualify the LSP with VS Code and JetBrains IDEs](../design/frontend.md#m110-editor-and-language-server-readiness) before the interface freeze. | Install the candidate VSIX and JetBrains ZIP in clean profiles. Open only Sundvik's entry file, navigate to an unopened dependency, edit it and recover from an error. Verify source diagnostics against the CLI and run the authoring tasks with users. |
| M11.1 | Freeze a documented language and library version, package and extension manifests, compatibility policy, supported targets, wire and checkpoint versions. Include the supported IDE, extension and server combinations. Resolve versioned external operations at preparation with signatures, authority and analytical capabilities. | Install from scratch. Rebuild a pinned study offline with its declared dependencies, data snapshots and provider versions. Migrate a supported earlier artifact and explicitly reject an incompatible dependency, checkpoint, protocol version or replay environment. |
| M11.2 | Reliability, resource limits and conformance suite. Combine generated valid and invalid programs, differential execution, parser and decoder fuzzing, long runs, fault injection, cancellation and repeated restore. | No partial publication, silent loss of audit records or unauthorised disclosure. Explain the first divergence. Account for retained memory after teardown. Publish repeatable test commands and unresolved platform gaps. |
| M11.3 | Package the CLI, runtime, libraries, host, language server, VS Code extension (VSIX), JetBrains plugin (ZIP) and visual client. Publish the reference, tutorials, migration instructions, benchmark suite and reproducible research bundles. | A second environment installs both editor packages offline and repeats the M11.0 editing session. Reconstruct the fund, interconnected economy and M10.6 pricing study from source, run the stochastic intervention, resume a checkpoint and verify the claim and counterexample. Compare economic results, visibility and cost to declared acceptance limits. |

## Coverage and regression controls

The detailed specifications remain binding. Use their conformance tables
as regression suites as each capability becomes executable. The following
index identifies where to verify each cross-cutting requirement.

| Requirement | Primary steps | Evidence to retain |
| --- | --- | --- |
| A01–A03 composition, dependencies, emergence | M4.3, M5.1, M6.2, M7.1–M7.3 | [Graph checks](../design/graph.md#7-minimum-conformance-checks), port identities and price provenance |
| A04 accounting | M5.1–M5.2, M6, M7.4 | Balanced postings, rollback and claim migration |
| A05–A07 stochasticity, information, time | M5, M8.1, M9.4, M10.6d–f | [Execution cases](../design/execution.md#9-minimum-conformance-checks), driver histories, availability and priority |
| A08 dimensions | M4.4–M4.6, M6.4 | [Numerical contracts](../design/expressions.md#numerical-semantics), invalid unit combinations and rounding |
| A09–A10 assumptions and interventions | M4.7–M4.9, M8 | [Assumption tests](../design/assumptions.md#7-minimum-conformance-checks), candidate sets and intervention histories |
| A11 resolution | M7.4, M9.2–M9.4 | Migration inventories and response comparisons |
| A12–A13 replay and evidence | M4.9, M5.6, M8.4, M9–M11 | [Restore](../design/restore.md), [results](../design/results.md), first divergence and authorised views |
| A14 falsifiability | M8.5–M8.7, M10.6f–k, M11.3 | Study manifest, counterexamples, observable tests and holdouts |
| A15 experimental safety | M10.9a–l, M11.0–M11.3 | [Safety qualification](../design/experimental-safety.md#release-decision), adversarial controls, trusted premises, claim evidence, replay and closure of every finding |
| Empirical data and hybrid models | M10.6a–l | [Input, fitting and replay checks](../design/empirical-data.md), information sets, sample membership, numerical controls and memory bounds |
| External clients and authoring | M4, M10–M11 | [Frontend checks](../design/language.md#acceptance-checks), [Editor sessions and LSP traces](../design/frontend.md#m110-editor-and-language-server-readiness), [client operations](../design/axioms.md#interface-for-external-clients) and reconnect tests |
| Compiler and runtime architecture | Every milestone | [AR09](../design/architecture.md#ar09-acceptance-criteria), [storage costs](../design/storage.md#acceptance), [P09](../design/performance.md#p09-require-evidence-for-performance-sensitive-changes) and an architectural review |
