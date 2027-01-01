# Millrace implementation plan

**Active phase — full implementation.** M1–M10 exit demonstrations pass.
The [M4 review](../reviews/m4.md) records the verified compiler scope,
limitations and owners. [Edition 1](../language/README.md) remains the
normative language target. The [M5 review](../reviews/m5.md) covers dynamic
runs. The [M6 review](../reviews/m6.md) covers markets, contracts and
accounting. The [M6.5 review](../reviews/m65.md) closes the work before
composition. The [M7 review](../reviews/m7.md) covers interconnected
economies and resolution changes. The [M8 review](../reviews/m8.md) covers
discovery, inference and testing. The [M8 follow-up](#m8-review-follow-up) closes the local research findings. The [M9 follow-up](#m9-review-follow-up) covers incremental reuse, memory limits and checkpoint exchange. The [M10 review](../reviews/m10.md) and [follow-up](#m10-review-follow-up) cover the simulation host and clients.

**Exit demonstration verified — [M10.8 model values and interpretations](../design/interpretations.md).**

The [architecture review](../reviews/m108.md) covers the release limits.
Run the [probability examples](../../examples/probability/README.md) and
[matched pricing probe](../../examples/probability/performance.md).

**In progress — [M10.9 experimental safety](roadmap.md#m109-experimental-safety).**
The [review follow-up](../reviews/m109.md#review-follow-up) records the
implemented checks and the boundaries of each guarantee. It covers fitted
inputs, trust revisions, provider identity, joint exposure, propagation
of numerical bounds, checked reports and offline research replay.
The [release review](../reviews/m109.md#architecture-review-and-release-decision)
keeps M11.1 blocked pending independent reconstruction and qualification
of the remaining routes against the [A15 design](../design/experimental-safety.md).

The [resource review](../reviews/resource-independence.md) records the
pre-release work on A16, its regression tests and the remaining physical
representation boundaries. The experimental safety qualification above
remains independent.

**Then — [M11 integrated release](roadmap.md#m11-integrated-release).**

[Continuous integration](ci.md) checks pull requests on Linux and Windows.
[Cross-machine qualification](qualification.md) exercises the release suite,
bidirectional study reconstruction and settlement replay. The remaining
safety review and packaged IDE checks are separate release criteria.

**M11.0 implemented, interactive performance accepted.** The maintainer
tested RustRover and VS Code and found live diagnostics effectively
immediate in both. The [VS Code extension](../../clients/vscode/README.md)
and [JetBrains plugin](../../clients/jetbrains/README.md) now expose
[declaration documentation](../design/frontend.md#declaration-documentation)
through their shared server. Both packaged Windows x64 servers passed
the editor and project transcripts, including unsaved edits to an imported
declaration's documentation and agreement with the CLI.

The earlier in-process checks passed on PyCharm 2026.3.2 and RustRover
2026.3.3. The new documentation assertions still need the full
[VS Code](xtask.md#vs-code) and [JetBrains](xtask.md#jetbrains-ides)
host runs. Here VS Code exited before running the suite and RustRover
could not bind its local startup socket. Repeat the
[authoring tasks](../design/frontend.md#m110-editor-and-language-server-readiness)
with the candidate packages before M11.1. The interactive feedback
does not measure concurrent remote clients or qualify other platforms.

**Exit demonstration verified · [M10.7 mathematical computation](../design/computation.md).**
The [architecture review](../reviews/m107.md) maps all eleven exit checks to
controls and records the fixes. Run [written numerical problems](../../examples/numerics/README.md)
and [North](../../examples/north/README.md) with the portable evaluator.
[Measurements](../benchmarks/computation.md) cover CPU batches, calibration,
memory, repeated pricing and the two-clock surface workload.

**Exit demonstration verified · [M10.6 empirical data and hybrid modelling](roadmap.md#m106-empirical-data-and-hybrid-modelling).**
[Written sources and studies](../language/empirical.md) connect Parquet and
CSV to model observations, point-in-time queries and protected samples.
[North](../../examples/north/README.md) exercises historical estimation,
rolling validation, calibration, paired pricing and holdout scoring.
[Credit and Sundvik](../design/research.md#supply-a-projected-observation-file)
also accept separate observation files. The
[history benchmark](../benchmarks/history.md) checks 100,000 paired
simulations from one 10 GiB capture. The [M10.6l review](../reviews/m106.md)
records the counterexamples, changes to each owner, clean build, independent
checks and limits for M11 readiness. Use the [reproduction commands](../reviews/m106.md#reproduction)
to repeat qualification.

**[Model composition](../language/models.md#nested-models-and-clocks) before M11.**
Nested model instances support live arguments, independent study, private
state and handler-selected advances. Annual experiments can substitute
a model by instance path. [Sundvik](../../examples/sundvik/README.md) exercises
persistent and checkout-local bindings. Its four sectors compose into a
[scenario](../../examples/sundvik/sundvik.mr) independent of the
[experiments](../../examples/sundvik/experiments.mr) and
[sector hypotheses](../../examples/sundvik/hypotheses.mr).
[Adaptive expectations](../../examples/dynamics/expectations.mr)
demonstrates simultaneous updates. See the [release measurements](../benchmarks/composition.md).

**[Source deployments](../language/deployments.md) complete for Sundvik.**
The annual run and named policy comparison now use Millrace modules.
The compiler expands calendar rules and selects services from source.
The CLI can also import or emit resolved jobs. The optional Python
examples consume the same program for independent ledger and forecast checks.

**[Sundvik annual example](../../examples/sundvik/README.md) complete.**
The named economy profile now admits singleton credit desks and workshops
alongside population actors. The example uses calendar-driven contracts,
paired loan terms and held-out predictions before the release freeze.

**[Pre-M11 architecture review](../reviews/pre-m11.md) complete.**
The dependency checks, evidence corrections and performance measurements
cover the current implementation. M11 release acceptance remains open.

**[UX1.9 review fixes](../reviews/ux19.md#follow-up-verification) complete.**
Repeat the tasks with users before freezing the affected interfaces in M11.1.
The UX1.5 evaluation prompted a [review of sustained simulation](../reviews/sustained.md).
Both M10.5 workloads pass. See the [architecture review and fixes](../reviews/m105.md).
Use the [coverage matrix](../design/frontend-coverage.md) and
[frontend plan](../design/frontend.md) to compare concrete layouts, work
and memory costs before choosing implementations.

The [full roadmap](roadmap.md) defines the steps and exit checks for
M4–M11. This file is the status register and implementation log. Update
both when scope changes. Retain the prototype results as regression controls.

## Milestones

| ID | Depends on | Status | Demonstration |
| --- | --- | --- | --- |
| [M1](#m1-a-fund-decision-from-definition-to-result) | Existing design | Complete | Define a fund in Rust, compile once, evaluate a population through the VM and inspect one decision |
| [M2](#m2-transactions-time-and-replay) | M1 | Complete | Execute settlement against a deadline, replay from a checkpoint and explain the first divergent event |
| [M3](#m35-verification) | M1, M2 | Complete | Derive the order threshold, compare paired runs and demonstrate all four diagnostic outcomes |
| [M4](roadmap.md#m4-written-programs-and-the-compiler) | M3 | Exit demonstration complete | Write, check, run, explain and regenerate studies with declarative models and procedural functions |
| [M5](roadmap.md#m5-time-information-and-stochastic-dynamics) | M4 | Exit demonstration complete | Combine continuous evolution, stochastic drivers, information and discrete events with replay |
| [M6](roadmap.md#m6-markets-contracts-and-accounting) | M5 | Exit demonstration complete | Derive prices and carry orders through clearing, settlement, funding and disclosure |
| [M6.5](#m65-implementation-log) | M6 | Complete | Preserve causes, obligations, dimensional checks and replay under changes in layout, observation and integration |
| [M7](roadmap.md#m7-interconnected-economies-and-resolution) | M6.5 | Exit demonstration complete | Compose an evolving economy, substitute mechanisms and migrate live state |
| [M8](roadmap.md#m8-research-inference-and-hypothesis-discovery) | M4–M7 | Exit demonstration complete | Generate, derive, falsify and empirically test claims with inspectable evidence |
| [M9](roadmap.md#m9-optimisation-parallelism-and-native-execution) | M4–M7 | Exit demonstration complete | Preserve economics across optimised plans, parallel workers, native kernels and distributed execution |
| [M10](roadmap.md#m10-simulation-host-tooling-and-visual-authoring) | M7, M8 | Exit demonstration complete | Author and control the same studies through the CLI, host, non-Rust clients and visual editor |
| [UX1.1–5](roadmap.md#ux1-toolchain-experience-and-output) | M8, M9, M10 | Evaluated | Study, compiler commands and simulation reports |
| [M10.5](roadmap.md#m105-sustained-economic-simulation) | UX1.5 | Complete, six review findings closed | Run and explain a ten-year economy and a heterogeneous stock market |
| [UX1.6](../reviews/ux16.md) | M10.5 | Complete | Evaluate research, policy responses and substitutions |
| [UX1.7](../design/cli.md#help-and-navigation) | UX1.6 | Complete | Discover commands and declarations, recover from mistakes and verify packages |
| [UX1.8](../design/host.md#study-editor) | UX1.7 | Complete | Follow the same question through authoring, evidence and revision comparison |
| [UX1.9](../reviews/ux19.md) | UX1.8 | Fixes verified | Automated walkthrough, design review and six fixes complete. Participant validation remains open. |
| [M10.6](roadmap.md#m106-empirical-data-and-hybrid-modelling) | M5, M8, M9, M10, M10.5, UX1.1–8 | [Exit demonstration verified](../reviews/m106.md) | Reproduce a hybrid pricing study from typed observations through fitting, simulation and holdout tests |
| [M10.7](../design/computation.md) | M9, M10.6 | [Exit demonstration verified](../reviews/m107.md) | Reusable checked methods, source pricing and independent numerical verification |
| [M10.8](../design/interpretations.md) | M10.5, M10.6, M10.7 | [Exit demonstration verified](../reviews/m108.md) | Typed projections, interpretations, exact joint enumeration, replay and evidence |
| [M10.9](roadmap.md#m109-experimental-safety) | M8–M10.8 | [In progress](../reviews/m109.md), required for Edition 1 | Enforce ES01–ES07 across every entry point, reproduce accepted and rejected studies, and close the [safety review](../design/experimental-safety.md#release-decision) |
| [M11](roadmap.md#m11-integrated-release) | M8–M10.9, UX1 | M11.0 in progress, M11.1 gated by M10.9 | Author and diagnose a project in VS Code and JetBrains IDEs, then install, exchange, migrate and reproduce complete research programs and their safety evidence across supported environments |

These are delivery dependencies. Work on independent foundations can
start earlier. In particular P01–P09 apply throughout, and M4 establishes
the portable optimisation boundary before scaling it in M9.

### M10.5 sustained economic simulation

The [review](../reviews/sustained.md) ranks six gaps and maps each to
[delivery and acceptance checks](roadmap.md#m105-sustained-economic-simulation).
The [baseline](../benchmarks/circulation.md) exercises the existing engine
at `8e933e4`. Reproduce it from the root with a release CLI and
`python -B docs/benchmarks/circulation.py`. The two-actor and market
controls establish a starting point. Both integrated workloads are outstanding.

**Accepted design.** Use the [three source drafts and
slice plan](../design/economies/README.md), [semantics](../design/economies/semantics.md),
[institutional contracts](../design/economies/library.md) and
[IR mapping](../design/economies/ir.md). Run `python -B docs/design/economies/check.py`
for syntax checks. The draft programs use proposed library providers
and grammar. They are separate from runnable examples and normative
Edition 1. M10.5a1 starts the singleton representation, M10.5a2 closes
the feedback loop and M10.5a3 generalises to populations. M10.5b1–b2
add recurrence, conditional event clocks and marks. M10.5b3 lets ordinary
functions define transforms of named random inputs.

**M10.5a1 complete.** The [singleton profile](../language/models.md#m7-singleton-actors)
and [payroll job](../../examples/dynamics/owners.json) project named owner,
role, account and endpoint identities into the existing simulation.
`Workspace::economy` evaluates an immutable source selection.
`Workspace::simulate_economy` accepts its resolved Model IR from Rust.
Both paths use the same source mechanism kernels, provider validation,
ledger and replay. [Tests](../../crates/millrace-frontend/tests/economy.rs)
cover forward references, emission, wrong-owner rollback, shared balances,
independent role state and replay. See the [release measurements](../benchmarks/owners.md).
The two external messages are a one-day control.

**M10.5a2 complete.** [Handlers and links](../language/models.md#m8-handlers-and-links)
close the loop in [turns](../language/examples/turns.mr) with one start.
[Tests](../../crates/millrace-frontend/tests/handlers.rs) cover Rust and
text selection, emission, guards, payload scope, observations, parallel
links, feedback limits and rollback. The [release comparison](../benchmarks/turns.md)
checks every payment and daily cash balance against the independent
numeric control in both ten-year arms, a refusal and exact restart.

**M10.5a2.1 complete.** The [dataset contract](../design/datasets.md) introduces
typed column buffers, projection with dependency closure and independent
writers. The five dataset slices precede populations.

**M10.5a2.2 complete.** The runtime exposes one accepted transition at a
time through `Run::step_into`. The Rust façade maps envelopes, postings,
state, observations, continuous and market decisions and closing cuts to
typed relations independently of history retention.

**M10.5a2.3 complete.** [Export a simulation](../design/datasets.md#writing-a-dataset)
with `-o DIR`. Parquet with Snappy is the default. CSV, projection,
segmented resume and independent Python readers share the same schema.

**M10.5a2.4 complete.** The [analytical commands](../design/datasets.md#analytical-commands)
share the dataset options. Applications can read compiler diagnostics,
selected model values, solve evidence, plans, study cases and witnesses,
comparison deltas and research vintages under the same contract.

**M10.5a2.5 complete.** The [architecture review](../reviews/datasets.md)
covers failure injection, independent readers, replay and measured
allocation, throughput and peak memory. Parquet rotates after 256
row groups per file. Use the ordered inventory for multipart tables.

**M10.5a3 complete.** [Fixed populations](../language/models.md#m9-fixed-populations)
support stable keys, roster import, shared layouts, creation samples and
family routing. The [release probe](../benchmarks/population.md) compares
zero through 100,000 workers with scalar controls. Regression tests cover
repacking, new members, ambiguous joins, duplicate commands, grants and
restore. [Periodic recording](../design/series.md) preserves member keys.

**M10.5b1–b2 complete.** [Occurrence clocks](../language/models.md#m10-occurrence-clocks)
add elapsed periods, pinned civil dates, replay lists, subsecond delays,
conditional intensities, shared jumps, versioned renewal adapters and
scoped mark samples. The runtime schedules against the next solver
crossing and queued delivery, preserves residual hazard across changes
and publishes clocks with the batch. [Replay and scaling](../benchmarks/clocks.md)
cover simultaneous events, gaps and folds, exact ties, zero rates,
changes to posted wealth, checkpoint continuation and a scalar control
through 100,000 actors. Try the [trader example](../../examples/README.md#simulate-order-arrivals).

**M10.5b3 complete.** [Function sampling](../language/functions.md#f6-innovation-bindings)
binds named primitive inputs at actor creation and in handlers. The
[runnable example](../../examples/README.md#sample-a-custom-order-size) combines
three source library functions with a user-defined block function. The
[release probe](../benchmarks/sampling.md) checks scalar and grouped paths,
recovery and allocation behaviour. General variable-length draw streams
remain outside this fixed-input feature.

**Standard library build.** [Library sources](../../stdlib/README.md) now
mirror module paths under `stdlib/std`. Cargo precompiles syntax and eligible
typed routines, and validates dependent procedures against the complete bundle.
[Probability](../../stdlib/README.md#probability) groups samplers and interpretations
by distribution. Distribution methods resolve through the receiver type.
[Time and finance](../../stdlib/README.md#time-and-finance) retain their
canonical quantities in the parent modules. Calendar services, accrual,
schedules and pricing live in child modules. The symbol catalog supplies
their declaring modules to the binder and host.
[The repository task](xtask.md#build-and-check-the-standard-library)
checks all modules with CLI progress. [Release measurements](../benchmarks/stdlib.md)
compare checking fresh workspaces before and after this change.

**M10.5c complete.** The [trade archive](../design/trade-archive.md) keeps
unsettled obligations resident, records per-venue settlement frontiers
in the checkpoint and streams verified history in fill order. The
[market control](../benchmarks/trade-archive.md) compares full and external
retention through 10,000 settlements. Recovery covers torn writes,
divergent tails, deferred clearing, missing evidence and older readers.

**M10.5d complete.** [Typed services](../design/institutions.md) bind written
commands to revolving credit, workshops and fully reserved order books.
Mandates rotate over stable custody accounts. Originations have distinct
serials, including refinancing at capacity. The [controls](../benchmarks/lifetimes.md)
cover daily closure, repeated default and recovery, loss of a mandate,
pending settlement and turnover independent of live state.

**M10.5e complete.** [Committed series](../design/series.md) support written
periodic experiments, typed projections, interval payments, counters,
dated observations and exact distributions. The CLI streams a separate
table and preserves open intervals through restart. Host reads replay
authorised windows on demand. [Checks and costs](../benchmarks/series.md)
cover full recomputation, delayed revisions, entry and exit, denied reads,
numerical equivalence, disconnects and ten-year output.

**M10.5f complete.** [Integrated runs and paired interventions](../benchmarks/sustained.md)
use [named service selections](../design/economies/selection.md).

**M10.5g complete.** [Six findings](../reviews/m105.md#closure) led to stricter
selection and interface checks, sparse staging, bounded scheduling,
compact messages and automatic daily reconciliation.

### Whole-system review before M11

[Review and measurements](../reviews/pre-m11.md) cover the Rust workspace,
editor protocol, Python clients and release workloads. `millrace-studies`
owns selected activations and study execution. `millrace-experiments`
projects committed simulation results. The textual frontend uses the
owners directly. Regression tests cover column aliases, failed solve
projection, source revisions, simulation discovery and editor overload.

### UX1.9 usability evaluation and architecture review

The [review](../reviews/ux19.md) separates reproducible task failures from
human questions. It covers discovery, clocks, publication, evidence navigation,
accessibility and the cost of serving results. The [examples](../../examples/README.md#follow-a-simulation)
now pair three questions with tested commands. The [follow-up](../reviews/ux19.md#follow-up-verification)
records the six changes, failure-path checks and cross-build measurements.

### UX1.8 editor and CLI workflows

**Complete.** [Studio](../design/host.md#study-editor) follows a named question
through a source edit, comparison and export. The simulation history has
the same revision baseline. The CLI and host share outcome classification
and proof annotations. A partial derivation remains open, including when
compared with itself.

Run `python -B clients/python/workflows.py` after the release build.
The withdrawn editor checks compare output values, proof steps, witnesses,
open findings and revision verdicts against the CLI, round-trip a saved
revision, export a 452-case study from its second page and verify the
committed trace and replayed decision. See the [walkthrough](../../examples/README.md#inspect-a-run-and-edit-the-model).

### UX1.7 command help and navigation

**Complete.** [CLI guidance](../design/cli.md#help-and-navigation) connects
worked examples, entry-module discovery and localised diagnostic notes.
Source and package commands share progress reporting. Verification shares
the compiler report and dataset format. The [navigation tests](../../crates/millrace-cli/tests/navigation.rs)
execute the help examples and check channel isolation.

### UX1.6 research and comparison reports

**UX1.6a complete.** [Comparison contract](../design/cli.md#research-and-comparison-reports) and shared paired estimators.

**UX1.6b complete.** Research reports separate domain verification, held-out gains, sampling assumptions, uncertainty and counterexamples. Use `--format json` for the replay record and `-v` for candidate details.

**UX1.6c complete.** Host comparison covers all pages and carries type signatures and declared premise context. Revision reports distinguish interventions within a study from changes between modules.

**UX1.6d complete.** Paired source economies share a checked period grid and random addresses. Sum flows, close stocks, count missing pairs and stream estimates with bounded trade retention. Added named credit and settlement policies and analytical output.

**UX1.6e complete.** Optional `--explain` aligns actual decision batches in the first pair and links committed sends to recipients within each arm. Later observations stay distinct from verified delivery links. Export the same differences with `decisions`.

**UX1.6f complete.** Substitution assessment compares complete quartets under both policies, scores declared baseline and response limits and separates observed run costs. Includes the annual evaluation recipe.

**UX1.6g complete.** [Evaluation and architecture review](../reviews/ux16.md) closed the findings on publication, sampling precision, localization and repeated work. Release checks reproduce both annual policy responses.

### UX1.5 simulation reports

Follow the [fund and funding examples](../design/cli.md#simulation-reports).
Check that a reader can identify who owes whom, follow a fill through
settlement, distinguish input, calendar and generated deliveries and
replay an exact batch checkpoint. The evaluation led to M10.5.

- Time and identity come from the committed runtime and the shared
  delivery ID ranges. The driver reports progress at transition boundaries.
- Human reports preview activity in bounded space. Structured output
  carries every retained record with its market event when applicable.
- [Process tests](../../crates/millrace-cli/tests/simulation_output.rs)
  cover horizon and batch boundaries, failure, retention and byte-exact
  replay. See the [release measurements](../benchmarks/ux1.md#ux15-simulation-output).

### UX1.4 compiler commands

The [four examples](../design/cli.md#compiler-commands) were reviewed before
UX1.5. Each demonstrates a different question about program behaviour.

- `check` lists the supplied modules and counts their declarations.
- `run` shows supplied and defaulted inputs and the selected results.
- `eval` identifies the declaration and displays its value. Both commands
  expose exact solve evidence and keep rank warnings visible.
- `inspect` describes the declared interface and selected execution plan
  without running the model. Verbose mode expands the plan.

These commands share progress, layout, exact quantity rendering and the
machine envelope with `study`. Array elements stream in logical order.
The [process tests](../../crates/millrace-cli/tests/tools.rs) exercise
machine equivalence, source locations, failure and terminal ordering.
See the [release measurements](../benchmarks/ux1.md#ux14-compiler-commands).

### UX1.1–UX1.3 study presentation

- **UX1.1** defines the [CLI contract and evaluation tasks](../design/cli.md).
- **UX1.2** adds shared command options, versioned workflow events, terminal
  progress and English and Swedish labels. The engine reports work at
  execution boundaries and never formats output.
- **UX1.3** implements human, JSON and JSON Lines views of `study`.
  Experiments show interventions, hypotheses can show a counterexample
  and queries expose conditional solutions or minimal supports. The
  driver owns search budgets and checkpoint publication. The renderer
  borrows a case, derivation or proof at a time.

Run `cargo test --locked -p millrace-cli` for the
[golden reports](../../crates/millrace-cli/tests/golden), stream equivalence,
diagnostics, explanation and resume cases. See the [release measurements](../benchmarks/ux1.md).
See [UX1.9](../reviews/ux19.md) for the automated accessibility checks.
Human task timings and assistive technology trials remain open.

### M10 review follow-up

The [review disposition](../reviews/m10.md#follow-up) and [measurements](../benchmarks/m10-followup.md)
cover the local host changes. Use the M10 checks below and run
`python -B clients/python/host_probe.py` against the release CLI.

- Revoke grants on release and preserve source and branch ancestry.
- Encode trace and column pages directly. Index actor projections lazily.
- Admit by bytes, preflight images and reject excess history before commit.
- Cancel reads, bound summary previews and replay from a verified ancestor.
- Recover from embedded images and retry audited commands by ID.
- Carry explicit declaration identities across checked renames and moves.

UX1 still owns human workflow and accessibility evaluation. M11 owns
cross-version migration and release compatibility.

### M10 implementation log

The [host guide](../design/host.md), [review](../reviews/m10.md) and
[release controls](../benchmarks/m10.md) cover the private simulation host.
No Edition 1 syntax or economic semantics changed.

| Step | Evidence |
| --- | --- |
| M10.1 | Owner, scoped research and participant grants. Reject session swaps, omitted scope, stale edits, cross-run access and revoked cursors. Replay the fund order against the original inputs and named premises. |
| M10.2 | Snapshot, successor, gap, resync, pause, two step units, cooperative resume, checkpoint branches and scheduled topology edits. Restart with pending work. Compare all 40 fund records, market events and final evidence to the direct CLI. Refuse exhausted audit, damaged journals and a concurrent writer. |
| M10.3 | Separate Rust and Python clients, CLI comparison and export. Exercise all four diagnostic outcomes. Resolve use and definition in both historical and edited LSP snapshots. |
| M10.4 | Round-trip Rust ScenarioIr, source and generated studies. Regroup the visual graph, change the venue guard, verify the first divergent proposal at index 7 and inspect the original order at index 8. Rebuild and evaluate a discovered credit hypothesis. |

Run from the root with Python 3 and Tk. The two graphical checks use
withdrawn windows. The host benchmark compares all final image digests.

```sh
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo build --locked --release -p millrace-cli -p millrace-lsp
python -B clients/python/acceptance.py
python -B clients/python/studio.py --smoke
python -B clients/python/studio.py --source examples/research/credit.mr --research examples/research/credit.json --smoke
python -B crates/millrace-lsp/tests/editor.py
cargo bench --locked -p millrace-host --bench observation
```

### M9 implementation log

The [execution guide](../design/scaling.md), [review](../reviews/m9.md)
and [release probes](../benchmarks/m9.md) cover the four slices. No
language change is required. The VM remains the default.

| Step | Shipped boundary | Exit check |
| --- | --- | --- |
| M9.1 | Budgeted rewrites with origin maps, guarded exact folding, scalar and vector decisions, register liveness, fusion and first-demand loop invariants | Compare every pass with independent results, including faults and empty loops. |
| M9.2 | Reusable pool, bounded partition views, serial publication and lower checkpoint allocation traffic | Match one million rows, reverse dispatch and sparse retries. |
| M9.3 | Statically linked Rust generation for exact scalar plans | Run the same fund and mandate, reject a mismatched body and restore a VM checkpoint with native code. |
| M9.4 | Trusted partition requests, causal barriers, exchange edits and consistent recovery | Lose a worker, inject a late dependency, cancel, retry and restore the same settlement. |

```sh
cargo xtask fmt
cargo xtask fmt --check
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --release -p millrace --test reference --test bytecode -- --ignored --test-threads=1
cargo test --locked --release -p millrace-runtime --lib -- --ignored --test-threads=1
cargo build --locked --release -p millrace-lsp -p millrace-cli
python -B crates/millrace-lsp/tests/editor.py
python -B docs/language/check.py
python -B docs/language/check_solutions.py
python -B docs/language/mutations.py
cargo run --locked --release -p millrace --example scaling
cargo run --locked --release -p millrace --example distributed
cargo bench --locked -p millrace --bench scaling --bench allocations --bench dynamics
```

### M9 review follow-up

The [assessment](../reviews/m9.md#follow-up-before-m10) and
[release controls](../benchmarks/m9-followup.md) cover invalidation of
local constant facts, shared team reservations, scheduling skewed work,
wide output views, worker image reuse and publication after storage
acknowledgement. Repeat the M9 commands above. M10 owns the host store,
authorisation and client projection boundary. Keep privileged worker
messages separate from viewer data.

### M8 review follow-up

The [assessment](../reviews/m8.md#follow-up-before-m9) and
[measurements](../benchmarks/m8-followup.md) record changes to historical
lookup, dependency evidence, typed grid discovery, search retention,
intervention plans and inference. Reproduce the [two-process search](../design/research.md#streaming-and-restarting-a-support-search)
and run the following controls.

```sh
cargo test --locked -p millrace -p millrace-cli --test research
cargo test --locked -p millrace-frontend --test feedback
cargo bench --locked -p millrace --bench research
```

### M8 implementation log

The [research guide](../design/research.md), [review](../reviews/m8.md) and
[measurements](../benchmarks/m8.md) cover the integrated change. Locate
the introducing revision with `git log -1 --diff-filter=A -- docs/reviews/m8.md`.

| Step | Demonstration | Adversarial check |
| --- | --- | --- |
| M8.1 | List the code premise and the desk rule effective for one observer | Reject ambiguous overrides, replay old revisions and exclude private entries |
| M8.2 | Classify finite evidence and enumerate minimal supports | Compare all three-input truth tables, interrupt and resume, corrupt a 130-member proof and compile 70 written candidates |
| M8.3 | Differentiate a shared square, inspect the shortfall kink, compare finite lot changes and indicator derivatives | Leave a floor at an integer and a zero divisor open |
| M8.4 | Move the order deadline, then permit a response. Compare cash and goods on a common grid | Reject inconsistent holds and replay early and late switches from a common checkpoint |
| M8.5 | Fit a known line, check the separate objective search, integrate an exponential and replay addressed draws | Reject non-identifiable data, exhausted budgets and non-finite objectives |
| M8.6 | Reparse the generated proxy and both counterexample studies | Disprove an incorrect hint, retain an unsuccessful search and withhold a prediction from partial work |
| M8.7 | Preserve the held-out miss and compare with the training majority over twelve declared trials | Inject a future feature, deny an overlap and withhold inference without independence |

```sh
cargo build --locked --release -p millrace-cli
target/release/millrace research examples/research/credit.mr --manifest examples/research/credit.json --emit target/prediction.mr
target/release/millrace study target/prediction.mr AboveCut
target/release/millrace study target/prediction.mr BelowCut
cargo test --locked -p millrace -p millrace-cli --test research
cargo bench --locked -p millrace --bench research --bench network --bench supports
```

### M7 implementation log

The [network guide](../design/network.md), [review](../reviews/m7.md) and
[measurements](../benchmarks/m7.md) cover one integrated change. Locate
the introducing revision with `git log -1 --diff-filter=A -- docs/reviews/m7.md`.

| Step | Demonstration | Adversarial check |
| --- | --- | --- |
| M7.1 | Nested scopes, parallel reports, typed policy results and a written VM model | Reject a dormant currency mismatch with both endpoint keys. Bound zero-delay feedback. |
| M7.2 | Replace a producer at a committed sequence and replay the pending delivery | Reject partial edits, stale commands and key reuse. Count visits up to 262,144 producers. |
| M7.3 | Verify production, cross-border flows, credit, orders, consumption and cash by hand | Reconcile before settlement. Detect unequal fees behind equal fill indices. |
| M7.4 | Replace a population, switch policies live or from a checkpoint and compare three distributions | Reject changed contracts and demonstrate a statistically inadequate compatible policy. |

```sh
cargo run --locked --release -p millrace --example economy
cargo test --locked -p millrace -p millrace-cli --test network --test dynamics
cargo bench --locked -p millrace --bench network
```

### M6.5 implementation log

See the [contracts and migration notes](../design/hardening.md),
[architectural review](../reviews/m65.md) and [release measurements](../benchmarks/m65.md).

| Step | Scope | Change |
| --- | --- | --- |
| M6.5a | Stable identities and stochastic addressing | [#26](https://github.com/lejmer/millrace/pull/26) · [`b7288ca`](https://github.com/lejmer/millrace/commit/b7288caa573f3ec0e51c5f768d9f64a618c7ed22) |
| M6.5b | Settlement and debt after grant expiry | [#27](https://github.com/lejmer/millrace/pull/27) · [`5b6a826`](https://github.com/lejmer/millrace/commit/5b6a82617f9a5bad0d9c5381a394a0e504c27855) |
| M6.5c | Compact messages and trace spans | [#28](https://github.com/lejmer/millrace/pull/28) · [`2632367`](https://github.com/lejmer/millrace/commit/26323670c5da227696bc9e5cdd5b2e00b75c276c) |
| M6.5d | Observation dependencies and replay | [#29](https://github.com/lejmer/millrace/pull/29) · [`e160150`](https://github.com/lejmer/millrace/commit/e1601503f611b300223c5385d462d641dbfcb473) |
| M6.5e | Dimensional validation of joint equations | [#30](https://github.com/lejmer/millrace/pull/30) · [`841c701`](https://github.com/lejmer/millrace/commit/841c701de438615d3fa98e4a85cfd023ddb362b6) |
| M6.5f | Independent integration and common commits | [#31](https://github.com/lejmer/millrace/pull/31) · [`3aba501`](https://github.com/lejmer/millrace/commit/3aba501cf2f3c7da830d703ed839722a322cbed2) |
| M6.5g | Architecture review, regression fixes and release measurements | [#32](https://github.com/lejmer/millrace/pull/32) |

The standard workspace run passed 408 tests. The ten opt-in measurements
also passed when run separately in release mode. The full controls are
reproducible from the repository root.

```sh
cargo xtask fmt --check
cargo test --locked --workspace --no-fail-fast
cargo test --locked --release -p millrace --test reference --test bytecode -- --ignored --test-threads=1
cargo test --locked --release -p millrace-runtime --lib -- --ignored --test-threads=1
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo build --locked --release -p millrace-lsp -p millrace-cli
python -B crates/millrace-lsp/tests/editor.py
python -B docs/language/check.py
python -B docs/language/check_solutions.py
python -B docs/language/mutations.py
cargo bench --locked -p millrace --bench market --bench dynamics
```

### M6 implementation log

M6.1 through M6.4 shipped together in [PR #24](https://github.com/lejmer/millrace/pull/24)
at [`afd2150`](https://github.com/lejmer/millrace/commit/afd2150fcb5a2281ca0156f4aecbc835df2713d9).
All 533 files on main matched the verified workspace. The standard
workspace run passed 392 tests and ignored ten opt-in tests. Formatting,
all-target Clippy with warnings denied, release CLI and editor checks,
grammar, exact certificates and mutation witnesses passed.

See the [market guide](../design/markets.md), [AR08](../design/architecture.md#ar08-rust-workspace-boundaries),
[architecture review](../reviews/m6.md) and [release measurements](../benchmarks/m6.md).
The table uses the repository root as the working directory.

| Step | Reproduce | Independent control and adversarial case |
| --- | --- | --- |
| M6.1 | `cargo test --locked -p millrace --test markets` | Principal 1,000 plus 50 interest, less 300 repaid and 500 recovered leaves 250 to write off. Reject invalid grants, expired historical handles and an inconsistent posting without publishing a staged mark. |
| M6.2 | Same test target, especially `price_time_partial_fills_and_costs` and `venue_alone_resolves_simultaneous_withdrawal` | At 99 with multiplier two, fills of four and one cost 990 plus five. Reverse IDs and input order for all three tie rules. Reject an independent print and competing cross-venue reservations. |
| M6.3 | `cargo run --locked --release -p millrace --example markets` and the joint tests above | Adding the two rows gives 2q = 12. Price 97 clears four and two units. Reject a short book, ambiguous root, infeasible grid and exhausted uniqueness check. Verify the alternative under the explicit fallback rule. |
| M6.4 | `cargo test --locked -p millrace-cli --test dynamics` and the market target above | The original fund buys two at SEK 24. Immediate settlement avoids the bridge loan. Restart three times across processes. Gross gaps are 82 and 91 while net clearing succeeds. Reject an inverted FX pair. |

Reproduce performance with `cargo bench --locked -p millrace --bench market --bench dynamics`.
The bounded solver handles integral linear grids. Market mechanisms
are configured in typed simulation manifests. Use versioned account
grants and regenerate M5 checkpoints. M7 owns coordinated liquidity
policies and live migration. M6.5 narrowed common payloads and bounded retention.
[M9](../benchmarks/m9.md#history-and-recovery) measures decoder memory costs.

### M5 implementation log

M5.1 through M5.6 shipped together in [PR #22](https://github.com/lejmer/millrace/pull/22)
at [`9df316c`](https://github.com/lejmer/millrace/commit/9df316cb25106a1223ebb6c34facdb80f352cf3f).
The merged tree matched the verified workspace. All 376 active tests passed.
Ten opt-in measurement tests were excluded by the standard harness.
Clippy passed for all targets with warnings denied, as did the repository
formatter check, release editor transcript and grammar mutation checks.

The [simulation guide](../design/dynamics.md) records clock, information,
integration and replay contracts. See [AR08](../design/architecture.md#ar08-rust-workspace-boundaries),
the [review](../reviews/m5.md) and [release measurements](../benchmarks/m5.md).

| Step | Reproduce | Independent control and adversarial case |
| --- | --- | --- |
| M5.1 | `cargo test --locked -p millrace-cli --test dynamics` | Posting precedes disclosure. Reject a dormant unauthorized balance read and an injected output. Rust also checks duplicate consumption. |
| M5.2 | `cargo test --locked -p millrace --test dynamics` | Reordered withdrawals leave SEK 30. Reject missing priority, ambiguous calendar times and unbounded feedback. |
| M5.3 | `cargo run --locked --release -p millrace --example dynamics` | The linear capacity reaches 40 in 180 seconds. Splits and vetoes preserve one offer. Latency and check priority give shortfalls 0, 40 and 0. |
| M5.4 | `cargo test --locked -p millrace --test processes` | Shared addresses agree across consumers. Unrelated sends and four workers preserve shocks. Reject rounded uniform endpoints and demanded unresolved drivers. |
| M5.5 | `cargo test --locked --release -p millrace --test processes -- --nocapture` | Check bridge moments, oscillator, jump compensation, gamma, a delay law and arrival at 90 seconds. Reject mismatched integrals and indistinguishable hazard renewals. |
| M5.6 | Run the CLI and process tests above, then `cargo bench --locked -p millrace --bench dynamics` | Cross-process restart before and after the crossing and before approval. Reject a changed source or damaged checkpoint. Report paired uncertainty and numerical disagreement separately. |

The retained limits are the typed storage boundary, trusted extension and
checkpoint contract, grid monitoring for non-monotone processes and
model-specific approximation checks detailed in the guide. M6 can extend
the accounting domain without changing the execution order.

### M4 implementation log

- **M4.1a** — [PR #2](https://github.com/lejmer/millrace/pull/2) delivered
  the initial syntax draft and four worked investigations. This records
  source design only. The examples still run through the Rust API.
- **Before M4 implementation** — [Edition 1](../language/README.md) sets
  the normative lexical and syntactic EBNF, semantic rules and
  [conformance cases](../language/conformance.md). Run
  `python docs/language/check.py` to check grammar references, the rule
  index and example syntax. The checker performs no semantic analysis.
- **M4.1b** — [Initial production coverage and traces](../design/frontend-coverage.md)
  against the [Edition 1 baseline](https://github.com/lejmer/millrace/commit/f9821bd2fa45eb1aac3f9bbda73e94f16986cbc3).
  The [Bray review](../design/frontend.md#bray-reuse-decisions) maps candidate
  ports to owners and checks. The [roadmap](roadmap.md#m42m49-implementation)
  schedules the first editor integration at M4.2g. The [inventory check](../design/frontend-coverage.md#reproducing-the-inventory-check)
  originally covered 20 lexical and 62 syntactic productions. Existing
  release examples `subtraction`, `threshold`, `requirements`, `experiments`
  and `settlement` provide controls, including fixed and dynamic 130%
  portfolio failures. Reproduce each with
  `cargo run --release -p millrace --example NAME`.
  This design step changes no compiler code. M4.1c
  measures candidate storage and query costs.
- **M4.1c–d and M4.2** — [Syntax measurements](../benchmarks/m4-frontend.md)
  and [implementation interfaces](../design/frontend.md#implemented-interfaces).
  The Rust parser consumes the Edition 1 cases and runs differential edit
  checks. The LSP transcript tests incremental sync and syntax services.
  The [review probes](../benchmarks/m4-frontend.md#review-controls) cover
  mutations, peak working sets, semantic layouts and generic instance
  reuse. The editor check runs at the protocol boundary.
- **M4.3–4.4, first M4.7 and M4.9 paths** — The binder resolves module
  interfaces, imports, aliases and model definitions. Generic quantities
  expand from the Edition 1 finance source. Exact integer, rational and
  Boolean models use structural units during binding, then validated
  storage magnitudes in shared Model IR. The CLI compiles to the existing
  execution plan, verifier and VM. The editor uses the same workspace for
  navigation, completion and model diagnostics. Model queries validate
  transitive source dependencies. The package pins the edition and SHA-256
  of each canonical module, with exclusive publication.
  `cargo test --release -p millrace-cli -p millrace-frontend` runs the
  subtraction, currency, contract, alias, incremental, package round trip
  and all 13 fund rows. Subsequent steps add typed calls, guards and postconditions.
  `check` validates imports, constants, concrete procedures, model outputs
  and supported study declarations. A successful check alone cannot certify
  uninstantiated bodies or every dynamic execution path.
- **CLI boundary** — Clap owns typed command arguments, usage and help.
  `ModelProgram` selects outputs and checks. `PreparedActivation` reuses
  their verified kernels across single-row calls. The client renders the
  same structured issues as the editor through `codespan-reporting` or
  JSON Lines. Locations use one-based line and column and zero-based
  half-open UTF-8 byte ranges. Command usage errors exit 2, compiler and
  I/O errors exit 1. Check with `cargo test --release -p millrace-cli`.
- **M4.5–4.6 and function contracts** — Named and positional calls,
  defaults, higher-order functions, records, native arrays and generic
  specialisations compile through typed routines and portable control flow.
  The VM limits depth, loop work and instructions. It caches shared
  constants during an evaluation. The CLI and editor surface rank loss.
  `eval --evidence` prints the solve method, effective rank and squared
  residual per column. See [measurements](../benchmarks/m4-frontend.md#linear-algebra).
  The first model bridge evaluated closed procedure calls. For numerical limits and generic inference coverage, see the
  [review](../reviews/m4.md#remaining-risks). The solver rejects
  uncertified ranks. The array examples and exact reference cases run with
  `cargo test --release -p millrace-numerics -p millrace-frontend -p millrace-cli`.
- **M4.7–4.8, static studies** — The CLI and editor share diagnostics
  for concrete model and study bindings. Proofs over fixed inputs pin
  those values for later activations. `millrace study FILE NAME` runs
  all four [fund studies](../language/examples/rebalancing.mr) and the
  [closed venue cases](../language/conformance.md#four-roles-for-one-proposition).
  Scenarios expand by declaration identity. The binder checks producer
  conflicts and request roles. The study runner reuses worker scratch,
  partitions supported rational thresholds at the exact predicate cuts
  and classifies minimal supports with M3's witness propagation.
  Exhaustive proofs cover finite sets and bounded integer intervals.
  Other rational hypotheses try endpoints and the midpoint, retaining
  an open obligation if no witness refutes the claim. The partition
  conclusion is conditional on successful evaluation. The text study
  path currently handles one static instance, simple comparisons and
  one rational interval. Multiple instances, arbitrary case expressions,
  sampling and trajectory studies are outside this path.
- **M4.9, projection and verification** — `emit` projects one study and
  its module background with original spans, reparses and checks it
  before exclusive publication. Snapshot queries cache study and diagnostic
  results. Qualified symbols identify definitions across revisions, while
  local execution indices remain snapshot-specific. The
  [feedback controls](../../crates/millrace-frontend/tests/feedback.rs) compare
  generated and original bindings, verify an incremental venue edit against
  a cold build and rederive an affine plan conjecture on the semantic graph
  after a wealth edit. [Rewrite verification](../../crates/millrace-optimizer)
  permits sharing identical pure steps with identical origins. It checks
  demand, branch and operand order, and declines plans with attached
  requirements or observation protocols. The verified plan is opt-in.
  The current emitter uses source-backed modules. General synthesis of
  arbitrarily authored IR and revision migration across package editions
  remain separate work.
- **M4 review, contracts and demand** — The typed VM checks raw input shapes, finite values and callable signatures. Raw records require typed construction. Stack slots and retained solver evidence have separate budgets. Parameter, result, component, field and mutable local quantity boundaries retain their obligations. Function guards are sampled at entry. Static studies sample guards, enforce entry conditions, apply filters, demand per-arm results and check postconditions before returning a case. See [measurements](../benchmarks/m4-frontend.md#arm-and-phase-isolation).
- **M4 review, model calls** — Dynamic function calls and typed data
  now use the same routine compiler as constants. The model binder
  preserves dependencies, lazy selection and separate result contracts.
  The VM shares a demanded definition within an activation. `run` accepts
  array and complex inputs and exposes solve evidence. Static proofs over
  general calls conservatively require fixed demanded values. Symbolic
  threshold analysis is limited to the exact arithmetic graph.
  [Probe and controls](../benchmarks/m4-frontend.md#shared-model-definitions).
- **M4.1b.1** — [Edition 1](../language/README.md) now defines
  [type declarations](../language/types.md), [structural units](../language/quantities.md),
  aliases and re-exports, [native arrays](../language/arrays.md) and
  [linear solves](../language/solve.md). `python docs/language/check.py`
  compares 20 lexical and 79 syntactic productions with the updated
  index and coverage matrix. `python docs/language/check_solutions.py`
  verifies ten exact answers and rejects a non-minimiser and a non-minimum-norm
  solution. Compare these independent controls with the Rust solver in M4.5c.
- **M4 exit review** — [Findings, counterexamples and revisions](../reviews/m4.md)
  and [review evidence](#m4-review-evidence). Generic calls use supplied
  static types, expected results, callable signatures and unit cancellation.
  Reject inconsistent parameters and changing recursive specialisations.

Use the [architecture contract](../design/architecture.md) and
[performance rules](../design/performance.md) for all milestones. Follow
AR08 for ownership from the first implementation. Publish changes through
feature branches and pull requests. [CI](ci.md) checks both Windows and Linux.

## Prototype evidence and scope

The [exit review](../reviews/m3.md) identified four risks. See the
[follow-up](#m3-review-follow-up) for the repairs and remaining limits.
The prototype asked two questions.

1. Can Millrace derive when a return in asset A triggers an order for
   asset B, execute the model and explain why the order appeared or
   disappeared under an intervention?
2. Can a researcher spot a mistake in the model or experiment, understand
   its consequences and correct it? Demonstrate [all four diagnostic
   outcomes](#m3-diagnostic-acceptance-cases) alongside the successful run.

The results below establish the modelling and reasoning infrastructure
for the reference cases. They make no claim about fills, price impact or
a trading edge. M1–M3 used the Rust API and excluded parsing and emission.

## M1. A fund decision from definition to result

### What should run

Run the completed M1 example from the workspace root.

```sh
cargo run --release -p millrace --example rebalance
```

The example constructs the [cross-asset model](../design/expressions.md) with
the [venue access condition](../design/assumptions.md). A single activation
evaluates a population of fund decisions. The output identifies each
instance, its signed target adjustment, submitted buy lots, submitted
shares and the rule that allowed or blocked the request. Zero lots means
no submission. A positive quantity is an order request only.

Use the [13 acceptance cases](../fixtures/rebalance.csv) as independent inputs
and expected results. Each row represents a separate decision starting at
target weights. Order and row number have no economic meaning.

- `wealth_ore` and `price_b_ore` are integer öre, with 100 öre per SEK.
  Price is per share of B. Weight columns use basis points divided by 10,000.
- The return is the exact signed ratio `return_a_num / return_a_den` with
  positive denominator. B and cash earn zero. No fees or external flows.
- `shares_per_lot` is a positive integer. `venue_open` gates submission.
  It cannot change the desired adjustment.
- `expected_*` fields are test assertions. Keep them out of the model inputs,
  compiled plan and example's decision logic. Use `case_id` only to correlate
  results. The example must work with new inputs and reordered rows.

Construct the original calculation as a typed expression. Revalue the initial
positions, compute target B value and subtract the current B value. Clamp the
signed adjustment at zero for purchases, divide by the cost per lot and round
down to whole lots. Gate submission on venue access. Build these steps with
general operations. No opcode, optimiser rule or scheduler branch may recognise
this scenario.

For the initial example use checked integer arithmetic with exact ratios
through the lot decision. Keep sub-öre intermediates until an explicit rounding
operation. Specify representable ranges and fail on overflow. A tolerance that
moves a buy threshold violates the test. This bounded arithmetic choice is
local to the example. It does not settle the numerical representation for all
future models.

### Workspace and compiler boundaries

[AR08](../design/architecture.md#ar08-rust-workspace-boundaries) is the
authoritative list of crate responsibilities. Its implemented section
tracks the Cargo workspace. Its planned section reserves ownership of
future work. Create each crate with its first implementation.

Use `cargo tree --workspace --no-dedupe` to inspect direct and transitive
dependencies. Keep the semantic IR crates independent of analysis,
compilation and backends. Symbols own type representation. All frontends
must converge before semantic checks. Execution lowering takes a validated
selection and emits immutable Execution IR.

M1.3.1 introduces `millrace-backend` for the borrowed batch and worker
contracts and `millrace-numerics` for bounded exact primitives.
[Unit powers](../language/quantities.md) and numerical values now share
`millrace-rational`. The [diffusion example](../language/examples/diffusion.mr)
checks cancellation of opposite half powers through the source frontend.
See the [release measurements](../benchmarks/stdlib.md#exact-unit-powers).
M1.3.2 adds `millrace-bytecode` for the format. M1.3.3 adds
`millrace-bytecode-emitter` for scheduling, allocation and instruction
selection. M1.3.4 adds `millrace-bytecode-verifier` for static checks.
M1.3.5 introduces `millrace-vm`. The independent adapter stays in
tests and benchmarks. Shared code generation needs a demonstrated common
responsibility. M1.4 introduces `millrace-storage` for columns and
`millrace-runtime` for activation and commit. Only assembly chooses a backend.

### Build sequence

Each row is a commit-sized objective with a check that can fail before the
next step. Keep the workspace buildable after every change.

| Step | Implement | Demonstrate before continuing |
| --- | --- | --- |
| M1.1 | Establish the initial Rust workspace. Provide typed IDs, quantity and unit checks, a Rust builder with named results and a validated plan for one subtraction. | Compile `target_B - current_B` to a typed operation with both source references. Reject SEK minus EUR and an unbound input, naming the offending IDs. No backend dependency. |
| M1.2 | Add the general arithmetic, comparison, branch, lot rounding and output operations used by the full expression. Bind instance columns, assumptions and guards. | Inspect one reusable plan. Check dimensions, invalid lot sizes, access violations and an unsupported operation before execution. Preserve the guard in provenance. |
| M1.2.1 | Separate symbols, semantic representations, analyses, orchestration and execution lowering. Give expressions and output uses separate identities. | Validate direct IR and builder models identically. Share a definition across roots. Inspect positive lot cost and its premises. Reject unchecked lowering. |
| M1.3.1 | Define numerical semantics, the backend contract and a scalar reference adapter in integration tests. | Check all 13 fund rows, bounded arithmetic against arbitrary precision, lazy failures, source identities and safe retries. |
| M1.3.2 | Define typed bytecode instructions, register banks, scalar and vector operands, structured control flow and source maps. | Represent the fund kernel, mixed domains, broadcasts and nested guards without model-specific instructions. |
| M1.3.3 | Emit guarded bytecode from the shared plan and allocate registers by liveness. | Inspect register reuse, bounded scratch, shared uses and a guarded quotient that cannot be hoisted. |
| M1.3.4 | Verify bytecode before execution. | Reject wrong types, malformed scopes, out-of-bounds slots and reads of lanes lacking a definite write. |
| M1.3.5 | Implement the vectorised VM behind the worker contract. | Run dense, partial, empty and sparse blocks. Inactive division by zero must remain unevaluated. |
| M1.3.6 | Compare both adapters and measure the VM. | Match the independent fixture, thresholds, selected failures and provenance across widths. Record P09 throughput, allocations and memory. |
| M1.4 | Add `millrace-storage` and `millrace-runtime`. Supply batch views, reuse workers and stage requests across one logical batch. Assemble the headless example. | Match dense, partial, empty and reordered sparse selections. Force failure in the last block and publish no earlier proposals. Reuse one prepared model for two independent runs. |
| M1.5 | Expose a versioned result projection, source references and an explanation for a selected decision. Add the first release probes. | Trace the SEK 48 adjustment through the one-share, two-share and closed-venue cases. Show the effective assumptions and the branch taken. Record P09 evidence. |

Run `cargo test --workspace` throughout development. By the end of M1,
also run the example in release mode and check the package dependencies.
Keep the fixture assertions separate from the scalar adapter so a shared
compiler error cannot make two backends agree on a wrong answer.

**M1 exit.** The command runs from a fresh checkout. The VM and the
independent adapter pass the same assertions through the same runtime.
Changing a runtime input reuses the plan. Clearing scratch between runs
does not change outputs. Refuse unsupported capabilities explicitly.

### M1.1 verification (historical)

The [initial implementation](https://github.com/lejmer/millrace/commit/a8b8c56743f43f67a162e836951ff833514e3a99)
and [six-crate refactor](https://github.com/lejmer/millrace/commit/a2e5611efb3e7a6d36dcac42a1d5ca58a591f71b)
use Rust 1.100.1. Run these commands from the workspace root.

```sh
cargo run --release -p millrace --example subtraction
cargo test --workspace
cargo test --release --workspace
cargo tree --workspace
cargo bench -p millrace --bench compile
```

The example shows the rational SEK subtraction for root 1. Slots 0 and 1
map to input IDs 42 (target) and 17 (current). All nine integration tests
passed in both profiles. They check operand order, shared inputs, rejected
duplicate declarations, missing inputs, and type errors including SEK minus
EUR. Errors name the offending inputs and root. Three tests cover independent
results, duplicate definitions and unknown roots. Cargo confirmed the six
workspace crates had no external dependencies. Numerical evaluation starts
in M1.3.

The original API attached an expression directly to a result. For the
current API see [M1.2.1](#m121-verification) and the [subtraction
example](../../crates/millrace/examples/subtraction.rs).

#### P09 compilation baseline

The parent revision `c04f7c67` had no compiler. This first baseline
measures compilation and dropping its result on one thread with an Intel
Core Ultra 9 275HX, Windows x86-64 MSVC and the optimised Cargo bench
profile. Each case uses a prebuilt model, 10,000 warm-up calls and seven
samples of 500,000 calls. The table gives nanoseconds per call across
sample means. Diagnostic formatting and model construction are excluded.

| Subtraction | Minimum | Median | Maximum |
| --- | ---: | ---: | ---: |
| SEK minus SEK | 45.0 | 48.4 | 67.0 |
| Right input missing | 7.3 | 7.7 | 8.0 |
| SEK minus EUR | 11.9 | 13.5 | 15.5 |

A separate run of the same benchmark executable observed a process peak
working set of 3,981,312 bytes, including startup and all three cases.
This is a small compiler probe. Runtime throughput, replay and driver
history do not apply yet.

The initial model stored N declarations in a B-tree. Compiling one subtraction
required at most two lookups. The successful plan occupies 64 bytes inline
on this target. It owns one dense input table so its lifetime is independent
of the builder. The table uses one allocation of 16 bytes for distinct IDs
or 8 bytes for a shared ID, freed on drop. Both error paths return inline
before allocation. These counts follow from the code and measured type
sizes. Allocator traffic, allocator overhead and isolated peak scratch
were not instrumented. Changing the bindings requires recompilation.

#### P09 comparison after the AR08 split

We rebuilt the same probe for the six-crate workspace and compared it with
the executable from `677b3d1c` using the settings above. Six alternating
rounds ran the original, the split with ordinary accessors and the split
with `#[inline]` on the original input and expression accessors. The table shows
the range of the six run medians in nanoseconds per compilation.

| Subtraction | Original | Split, ordinary accessors | Split, inline hints retained |
| --- | ---: | ---: | ---: |
| SEK minus SEK | 40.9–50.8 | 43.1–45.5 | 35.6–37.8 |
| Right input missing | 6.7–7.8 | 9.1–10.5 | 6.8–7.6 |
| SEK minus EUR | 9.7–12.6 | 14.6–17.1 | 6.8–8.3 |

The two hints let the compiler inline the lookups across crates. We kept
them because both rejection paths were slower without them. Separate
working-set runs observed 3,981,312 bytes for each of the original and
final processes. Timings varied under monitoring. These measurements cover
one named result and do not predict performance on larger models.

The model now owns separate B-trees for N inputs and R roots. They retain
O(N + R) space including tree nodes. Each insertion is logarithmic in its
own table and may allocate nodes during a split. Compiling one result adds
one root lookup to the two input lookups at most. Worst-case work is
O(log(R + 1) + log(N + 1)) with O(1) temporary space. Neither tree is
copied. The plan size, allocation pattern and measurement gaps above still
apply. An unknown root fails before input lookup or plan allocation.

### M1.2 verification (historical)

[Implementation 740bfdd3](https://github.com/lejmer/millrace/commit/740bfdd3b8f71fe2be8a3779434e8ce1536b1062)
adds the [fund definition](../../crates/millrace/examples/rebalance/fund.rs).
Run from the workspace root with Rust 1.100.1.

```sh
cargo run --release -p millrace --example rebalance
cargo test --workspace
cargo test --release --workspace
cargo tree --workspace
cargo bench -p millrace --bench compile
```

The compiler emits 18 shared definitions and three output destinations.
Seven instance columns supply wealth, weights, A's return, price, lot size
and venue access. B's zero return and zero net flows are separate fixed
premises. Each binding retains its catalogue ID and revision. The catalogue
currently selects one revision per ID for the model. Time-dependent scope
resolution and competing declarations remain future work.

The subtraction example now uses `ExpressionIr::binary` with typed operand
references. Inspect `inputs()`, `steps()` and `outputs()` on the plan.
Start evaluation from the requested outputs. A branch demands its guard
and the selected arm for each lane. Walking the step table eagerly would
violate the [expression rules](../design/expressions.md). The venue guard is
the input to the branch producing lots. Submitted shares consume that
result. The adjustment alone has no venue dependency.

All 22 tests passed in both profiles. One compiled schema accepted the
input fields of the 13 fixture rows. The tests reject incompatible units
and instruments, invalid fixed or per-instance grids, conflicting columns,
forbidden reads even in an inactive arm, invalid guards, cycles, unknown
premises and unsupported operations. A 10,000-definition graph with repeated
operands emits each definition once. M1.3 must verify numerical outputs,
overflow behaviour and inactive-lane safety. No expected values enter the
plan. The instance check covers representation and binding domains, with
joint constraints such as the weight sum left to the scenario.

#### P09 compilation measurements

The release probe compiles and drops a plan from an existing model on one
thread. Rust 1.100.1, Windows x86-64 MSVC, Intel Core Ultra 9 275HX.
Each case has 10,000 warm-up calls and seven samples of 500,000 calls
for subtraction or 50,000 for the fund. Entries give minimum, median and
maximum sample means in nanoseconds. The baseline uses the original
subtraction benchmark at `1a1e72a5`. No simulation, I/O, formatting,
random draws or replay are timed.

| Workload | M1.1 | M1.2 |
| --- | ---: | ---: |
| Valid subtraction | 47.8 / 50.6 / 52.8 | 267.6 / 282.6 / 289.4 |
| Unbound input | 9.0 / 9.7 / 10.6 | 199.7 / 203.2 / 207.4 |
| Currency mismatch | 9.3 / 9.7 / 11.7 | 255.2 / 262.1 / 272.6 |
| Full fund | Unavailable | 1,821.1 / 1,850.5 / 2,090.5 |

The single-operation regression includes graph traversal, cycle and column
checks, richer input metadata and building three tables. Even rejected
requests allocate compiler scratch. Initial M1.2 medians were 516.9 ns for
valid subtraction and 2,923.4 ns for the fund. Keeping eight index entries
inline, bounding initial input and step reservations at 32 each and trimming
finished tables reduced overhead. We accept the remaining cost once per
compiled model revision. Avoid recompilation per instance and revisit
reusable compiler scratch before running large hypothesis searches.

For V reachable definitions, E operand uses, I inputs, O requested outputs
and N total declarations, lookup and lowering take at most
O((V + E + I + O) log(N + 2)) work for valid models. Compiler indexes
and the explicit traversal stack use O(V + E + I + O) space. The plan
retains O(V + I + O) space. On this target the plan holds 48 bytes inline
and three boxed tables totalling 272 bytes for subtraction or 2,280 bytes
for the fund. The latter comprises 792 input bytes, 1,440 step bytes and
48 output bytes. Validating one row scans bound inputs without allocating
inside the plan. Separate runs observed peak process working sets of
3,989,504 bytes for the old probe and 4,100,096 for the new probe, which
also includes the fund. Allocator call counts, transient allocation bytes
and isolated compiler peak memory were not instrumented.

### M1.2.1 verification

This milestone implements the [semantic validation boundary](../design/architecture.md#semantic-validation).
The first command identifies the implementation commit in a checkout
with the project history. Run the checks with Rust 1.100.1.

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M1.2.1 compiler boundaries and align the design contracts"
cargo test --workspace --locked
cargo test --release --workspace --locked
cargo run --release -p millrace --example rebalance
cargo bench -p millrace --bench compile
```

The following examples use the current [compiler names](../design/architecture.md#compiler-naming-rules).

1. Build `ModelIr` directly or borrow it from a `ModelBuilder` with
   `model.as_ir()`. Use `model.define_expression(expression_id, expression)` and
   `model.declare_output(root_id, expression_id)`. The example uses roots
   101, 102 and 103 for expressions 6, 13 and 14.
2. `validate_outputs(model.as_ir(), &roots)` selects dependencies, resolves
   bindings and checks permissions, types and units. Its `ValidatedModelSelection`
   borrows this snapshot. Unselected definitions need not be complete.
   Multiple selections can coexist without rewriting the model.
3. `analyze_values(&selection)` optionally builds a `ValueFactTable`.
   Use `facts.direct_operands(fund::COST)` to follow the positive lot cost
   to its price and lot-size inputs and their premise revisions. Fixed values
   and unconditional positivity are supported. Path-sensitive reasoning,
   proof search and persistent incremental caches remain future work.
4. `lower_to_execution_plan(&selection)` produces the plan.
   `compile_outputs(model.as_ir(), &roots)` combines validation and lowering.
   A single output uses `compile_output(model.as_ir(), root)`. Execution IR
   checks slot structure. Its structural constructor alone provides no
   semantic certificate.

All 26 integration tests and one compile-fail doctest passed in debug
and release. [Semantic tests](../../crates/millrace/tests/semantic.rs)
exercise shared definitions, diagnostics from two authoring routes,
separate root selections, premises and branch-local knowledge. The doctest
rejects lowering a raw expression. Comparing the release example with
M1.2 after mapping source IDs and removing the new value report preserved
all 18 operations, nine bindings and three destinations. Numerical
execution and replay remain outside this milestone.

#### P09 analysis and lowering costs

Compared the M1.2 executable at `dba8c02d` with the refactor on the same
Intel Core Ultra 9 275HX, Windows x86-64 MSVC, Rust 1.100.1, one thread,
optimised bench profile. The same models were built before timing. Each
case uses 10,000 warm-up calls and seven samples of 500,000 subtraction
or 50,000 fund calls, including result teardown. Each cell gives minimum,
median and maximum sample means in ns per call.

| Operation | M1.2 | M1.2.1 |
| --- | ---: | ---: |
| Valid subtraction | 232.5 / 254.0 / 255.9 | 430.8 / 439.5 / 455.9 |
| Unbound input | 154.2 / 183.7 / 197.1 | 239.6 / 274.7 / 285.6 |
| Currency mismatch | 211.7 / 221.5 / 272.8 | 278.2 / 295.0 / 321.8 |
| Fund compilation | 1,527.3 / 1,568.1 / 1,635.3 | 1,701.0 / 1,853.2 / 1,959.9 |
| Fund semantic validation | Combined | 1,263.4 / 1,428.8 / 1,588.7 |
| Optional fund value analysis | Unavailable | 146.1 / 153.8 / 166.9 |
| Fund execution lowering | Combined | 329.1 / 387.3 / 421.2 |

The last two probes reuse a validated selection. Ordinary compilation
skips value analysis. Timings are independent and vary with host load.
The extra cost includes root lookup, separate analysis tables and a
structural pass over the emitted plan. Inlining cross-crate accessors
reduced the observed fund median from 2,194.0 to 1,853.2 ns in these
runs. We accept the remaining overhead per compilation for independently
inspectable analyses. Revisit temporary table reuse before large searches.

The preceding asymptotic bounds still apply. For V reachable definitions,
I inputs and O outputs, validation retains ordered definitions, input uses,
indexes, resolved bindings and types in O(V + I + O) space. The work stack
is released after dependency analysis. Value analysis adds one vector of
V facts, with dependencies read from the borrowed graph. Lowering retains
three boxed tables of exactly the prior sizes, 272 bytes for subtraction
and 2,280 bytes for the fund, plus 48 inline bytes each. Separate runs
observed process working-set peaks of 4,104,192 and 4,141,056 bytes
respectively for the old and new probes. This includes process overhead.
Isolated peak scratch and allocator calls and traffic were not measured.

### M1.3.1 verification

The [backend contract](../design/architecture.md#ar04-a-replaceable-kernel-backend)
and [numerical rules](../design/expressions.md#numerical-semantics) are
executable through a [test adapter](../../crates/millrace/tests/reference).
Use the following commands at the implementation revision.

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M1.3.1 exact arithmetic, backend contracts and scalar reference evaluation"
cargo test --locked --workspace
cargo test --locked --workspace --release
cargo test --locked --release -p millrace --test reference measure_reference -- --ignored --nocapture
```

Debug and release each passed 38 tests including two doctests. The release
probe runs separately. The scalar adapter evaluates the compiled plan
directly. This milestone covered the scalar path only.

- All 13 rows match the independent CSV for adjustment, lots and shares.
  At 2,499, 2,500 and 2,501 öre the one-share threshold produces zero,
  one and one lots respectively. A separate closed-venue case preserves
  a half-öre adjustment and skips an overflowing cost calculation.
- A guarded division checks active and inactive zero divisors. A failure
  in the last selected row preserves destinations and reports instance,
  root and expression. Retries reuse scratch. Fresh workers agree.
  Reordered selections, empty batches, invalid inputs, short outputs,
  invalid plans and a 20,001-step shared graph are covered.
- The [arithmetic oracle](../../crates/millrace-numerics/tests/exact.rs)
  uses test-only arbitrary precision for 5,929 ordered operand pairs,
  including signed endpoints, negative floor, cancellation and overflow.
  The production dependency graph remains free of external crates.

#### P09 scalar baseline

The parent revision `12325fc3` stopped at plan inspection. These are first
measurements for the reference evaluator, with no speedup claim. Rust
1.100.1, Windows x86-64 MSVC, Intel Core Ultra 9 275HX, one worker.
Cycle the 13 fixture rows in one dense batch, including closed venues.
Use one warm-up and seven timed calls. Verify all three outputs after
every call outside the timer. No random drivers, formatting, model
construction, input parsing or commits enter the timed loop. Preparation
and worker construction are single observations. Each timing triple
gives minimum, median and maximum mean nanoseconds per row.

| Rows | Prepare (µs) | Worker (µs) | Scratch bytes | ns/row |
| ---: | ---: | ---: | ---: | ---: |
| 1,000 | 6.2 | 24.5 | 72,792 | 716.3 / 814.1 / 950.8 |
| 10,000 | 2.9 | 209.7 | 720,792 | 689.2 / 721.2 / 787.1 |
| 100,000 | 3.6 | 1,764.8 | 7,200,792 | 694.5 / 711.2 / 742.2 |
| 1,000,000 | 11.0 | 18,928.1 | 72,000,792 | 671.9 / 708.7 / 726.6 |

A separate run gave 925.7 ns per row at one million, so host load matters.
The table run reached a process working set of 239,030,272 bytes including
the fixture, expected values, results, scratch and test harness. Isolated
allocator traffic and failing-call latency were not instrumented.

For V steps, I inputs, R roots and B maximum lanes, preparation scans the
steps and indexes columns and roots in O(V + I log(I+2) + R log(R+2))
work. For A selected rows the adapter takes O(I + R + A(V + I + R))
worst-case work at fixed precision. Each row clears V cache entries.
Only demanded operations run. Failed calls stop at the first fault and
skip the destination copy. The program borrows the plan and retains O(I)
binding metadata. Worker buffers reserve O(V + I + BR) payload once.
The explicit stack cannot exceed V entries. Repeated evaluation has no
allocation sites. The fund uses 792 fixed bytes and 72 bytes per lane
for staged values. This cost buys atomic test outputs for a whole call.
Use bounded blocks when comparing with the VM.

### M1.3.2 verification

The [bytecode representation](../../crates/millrace-bytecode) is independent
of emission, verification and execution. Inspect the [format contract](../design/architecture.md#ar04-a-replaceable-kernel-backend)
and reproduce the checks with Rust 1.100.1.

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M1.3.2 typed bytecode and source maps"
cargo test --locked --workspace
cargo test --locked --release --workspace
cargo test --locked --release -p millrace --test bytecode measure_tables -- --ignored --nocapture
cargo tree --locked -p millrace-bytecode --no-dedupe
```

Debug and release each passed 45 tests including three doctests. Both
release probes also passed separately. The scalar adapter still runs
directly against the execution plan.

- The [fund table](../../crates/millrace/tests/bytecode/rebalance.rs)
  represents all 18 plan steps and all three output uses with 26
  hand-written instructions. It preserves the venue guard, exact
  integer promotion, scalar reads and output ordering.
- The [nested guard table](../../crates/millrace/tests/bytecode/guards.rs)
  places division under two true arms and maps a shared predicate
  to two different output roots. The source table rejects mismatched
  lengths and out-of-range step and demand references.
- The [layout tests](../../crates/millrace-bytecode/tests/layout.rs) cover
  broadcasts, packed mask tails and register size overflow. A compile-fail
  example rejects an integer destination for a Boolean comparison.

M1.3.3 selects instructions from supported plans and assigns physical
slots. M1.3.4 must reject invalid programs before M1.3.5 can
execute them. The current source checks alone do not certify bytecode.

#### P09 bytecode storage baseline

Revision `74239588` had no bytecode representation. This first release
probe constructs and drops the fund table from an existing plan on
one thread, Windows x86-64 MSVC, Intel Core Ultra 9 275HX. After 10,000
warm-up iterations, seven samples of 100,000 iterations took 126.2 / 129.7
/ 135.4 ns per construction and drop (minimum / median / maximum sample
means). Printing, compilation and the register sizing queries are outside
the timed loop. The process working set peaked at 5,136,384 bytes,
including the test harness. No numerical evaluation or replay is timed.

The program occupies 112 inline bytes on this target. It borrows the
plan and retains 1,168 bytes in four nonempty boxed slices. The 26
instructions use 28 bytes each, the 26 source records use 16 bytes each
and the two constants use 24 bytes together. These sizes describe this
Rust build. They carry no serialisation or ABI guarantee.

Construction takes ownership of all slices and checks the source map
in linear time with constant auxiliary space. A length mismatch fails
immediately. A bad reference stops the scan at that entry. Retained
space scales with instructions and constants. Table inspection and
register sizing require no allocations. Transient allocation counts
and isolated peak memory were not instrumented.

The example deliberately gives intermediate vectors separate slots.
One integer and one rational scalar plus three integer and fourteen
rational vectors require $24 + 248B$ bytes for a block of width $B$.
The probe sizes the payload without allocating a worker.

| Lanes | Register payload (bytes) |
| ---: | ---: |
| 64 | 15,896 |
| 128 | 31,768 |
| 256 | 63,512 |
| 512 | 127,000 |
| 1,024 | 253,976 |

This excludes branch stack, alignment and staging. The next section
compares this baseline with liveness-based allocation.

### M1.3.3 verification

The [emitter](../../crates/millrace-bytecode-emitter) implements
[guarded scheduling and allocation](../design/architecture.md#guarded-emission-and-register-allocation).
The fund example displays the generated program with `--bytecode`.
Use the following commands at the implementation revision.

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M1.3.3 guarded bytecode emission and register allocation"
cargo test --locked --workspace
cargo test --locked --release --workspace
cargo run --locked --release -p millrace --example rebalance -- --bytecode
cargo test --locked --release -p millrace --test bytecode measure_emission -- --ignored --nocapture
cargo tree --locked -p millrace-bytecode-emitter --no-dedupe
```

Debug and release each passed 54 tests. The three release measurements
ran separately. The [fund test](../../crates/millrace/tests/bytecode/rebalance.rs)
compares the sequence of opcodes, constant pools and source records
with the M1.3.2 table. The program still has 26 instructions and 1,168
bytes of table payload. Re-emission gives the same instructions.

The [emission tests](../../crates/millrace/tests/bytecode/emission.rs) put
one quotient under two different guards, then demand it twice outside
both branches. The code contains three divisions. The last output reuses
the first unconditional evaluation. Other cases exercise repeated operands,
two writes to a branch destination, scalar and vector arms, exact
promotion, column aliases, constant interning and incompatible physical
signatures. A shared chain of 20,001 steps uses two scalar registers and
an explicit work stack. A 64-level graph with shared arms stops at the
512-instruction budget and returns no program.

The scalar adapter still passes all fund cases independently. Comparing
the numerical behaviour of generated code requires the verifier in
M1.3.4 and the interpreter in M1.3.5.

#### P09 emission and register storage

For the same fund plan, the [M1.3.2 baseline](https://github.com/lejmer/millrace/commit/d9abbba80b0bc83328b98a328e0cbae98a6b9795)
used 14 rational vectors and three integer vectors. The emitter uses
four and two respectively. Both versions use one scalar of each domain.
The register payload falls from $24 + 248B$ to $24 + 80B$ bytes, where
$B$ is the block width. At 256 lanes this saves 43,008 bytes per worker
(67.7%). Branch masks saved by the interpreter, alignment and staging
are outside these figures.

| Lanes | Hand-written bytes | Emitted bytes |
| ---: | ---: | ---: |
| 64 | 15,896 | 5,144 |
| 128 | 31,768 | 10,264 |
| 256 | 63,512 | 20,504 |
| 512 | 127,000 | 40,984 |
| 1,024 | 253,976 | 81,944 |

First emission measurements on Rust 1.100.1, Windows x86-64 MSVC,
Intel Core Ultra 9 275HX, one thread, release profile. Each call emits
and drops a program from a prebuilt plan or rejects a budget overrun.
Warm up for one tenth of the listed calls, then take seven samples.
The final column gives minimum, median and maximum mean microseconds
per call. No model compilation, random draws, numerical evaluation
or replay are included.

| Plan | Calls per sample | Retained table bytes | µs per call |
| --- | ---: | ---: | ---: |
| Fund | 10,000 | 1,168 | 1.77 / 1.84 / 1.95 |
| 100 shared maxima | 2,000 | 4,504 | 5.18 / 6.13 / 8.34 |
| 10,000 shared maxima | 20 | 440,104 | 1,081 / 1,345 / 1,882 |
| Shared arms, limit reached | 500 | 0 | 6.03 / 6.43 / 7.52 |

The hand-written fixture only assembles preselected instructions. Its
construction time excludes scheduling and allocation decisions. The
storage comparison makes no claim about VM speed. Peak process working
set was 9,281,536 bytes including the harness, prebuilt plans and a
retained sample. Transient allocator calls and isolated peak memory
were not instrumented.

For V steps, I inputs, R roots and K scheduled instructions, preparation
uses ordered maps for columns, roots and constants. With C distinct
constants, worst-case work is O(V + (I + R) log(I + R + 2) +
K log(C + 2)). The allocation scan itself is linear in K. Each operand
list has bounded length. Working storage is O(V + I + R + K) with bulk
vectors for instructions, source records, temporary values, scopes and
free lists. The finished program owns O(K + C) table payload and borrows
the plan. K can grow exponentially with nested shared arms, so callers
bound it explicitly. No scheduling or allocation occurs per lane.

### M1.3.4 verification

The [verifier](../../crates/millrace-bytecode-verifier) checks raw tables
against the plan using [structured scopes](../design/architecture.md#verification-and-execution).
Only successful verification produces a `VerifiedBytecodeProgram`.
The [fund example](../../crates/millrace/examples/rebalance/main.rs)
reports 26 verified instructions and a maximum branch depth of one.

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M1.3.4 guarded bytecode verification"
cargo test --locked --workspace
cargo test --locked --release --workspace
cargo run --locked --release -p millrace --example rebalance -- --bytecode
cargo test --locked --release -p millrace --test bytecode measure_verification -- --ignored --nocapture
cargo tree --locked -p millrace-bytecode-verifier --no-dedupe
```

Debug and release each passed 60 tests. All four release probes ran
separately. The verifier accepts both hand-written fixtures and the
emitter's allocations. The [negative cases](../../crates/millrace/tests/bytecode/verification.rs)
cover stale and unwritten registers, incorrect domains, shapes, slots,
constants and sources, in-place writes, a speculative division,
broken scopes, incomplete merges and invalid stores. Every truncated
prefix of the fund program fails at its first missing instruction.
The explicit stack handles 20,000 nested branches in a linear schedule.
The scalar reference still checks all 13 fund cases. Bytecode evaluation
and comparison against that reference start with the VM in M1.3.5.
Economic replay remains in M2.

#### P09 verification cost

Windows x86-64 MSVC, Rust 1.100.1 release, Intel Core Ultra 9 275HX,
one thread. Each timed interval covers one verification including
temporary storage cleanup. Table construction, emission and dropping
the verified program are outside the timer. Warm up with one tenth
of the listed calls. Report the minimum, median and maximum of seven
sample means, including timer overhead.

| Program | Instructions | Calls per sample | µs per verification |
| --- | ---: | ---: | ---: |
| Fund | 26 | 10,000 | 1.30 / 1.33 / 1.52 |
| 100 shared maxima | 102 | 2,000 | 5.67 / 6.23 / 7.64 |
| 10,000 shared maxima | 10,002 | 20 | 922 / 1,024 / 1,210 |
| 10 levels of shared arms | 5,118 | 50 | 105 / 113 / 122 |

The fund program retains the same 1,168 bytes of table payload.
The wrapper adds a depth count. Peak process working set sampled
during the verification probe was 9,269,248 bytes, including the test
harness, plans and table copies. Allocation counts and isolated peak
memory were not measured.

For V plan steps, I inputs, R roots, K instructions and S distinct
written slots, work is O(V + (I + R) log(I + R + 2) + K log(S + 2)).
Temporary space is O(V + I + R + S). Ordered maps track column and
root identities and the last writer per used slot. The verifier never
allocates from an unchecked register count. Each scope discards only
its own definitions. No per-lane storage or block width is needed.

### M1.3.5 verification

The [VM](../../crates/millrace-vm) prepares one verified program per plan
and target. The [subtraction example](../../crates/millrace/examples/subtraction.rs)
shows how to supply borrowed views and run a worker. See the
[execution contract](../design/architecture.md#verification-and-execution)
for mask handling, staging and deterministic failures.

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M1.3.5 vectorised bytecode execution"
cargo test --locked --workspace
cargo test --locked --release --workspace
cargo run --locked --release -p millrace --example subtraction
cargo test --locked --release -p millrace --test reference measure_blocks -- --ignored --nocapture
cargo tree --locked -p millrace-vm --no-dedupe
```

Debug and release each passed 65 tests. Both backends pass the same
[independent fund assertions](../../crates/millrace/tests/reference/fixture.rs)
for all 13 rows and the [worker contract tests](../../crates/millrace/tests/reference/contracts.rs).
The [VM tests](../../crates/millrace/tests/reference/vm.rs) exercise packed
Boolean results and nested masks across word boundaries, dense offsets,
partial and empty blocks, reordered and repeated rows, scalar broadcasts,
inactive zero divisors and retries with a shorter block. A later faulting
lane in the true arm cannot hide an earlier fault in the false arm or a
subsequent root. No output changes on failure. The tests also check the
instruction budget and worker payload. Logical batch commit and economic
replay remain in M1.4 and M2 respectively.

#### P09 first block measurements

Baseline is the scalar adapter from [M1.3.4](https://github.com/lejmer/millrace/commit/7ea3be68f2273f5613c0961b11dbfe598ea8c34d),
run in the same release test binary as the VM. Rust 1.100.1, Windows
x86-64 MSVC, Intel Core Ultra 9 275HX, one worker. Each sweep cycles the
13 fixture rows 2,048 times (26,624 decisions). Dense ranges run forward.
Sparse lists traverse the same rows in reverse order. These lists
exercise indexed reads, with no change in activity or economic workload.
One warm-up sweep precedes seven timed sweeps per configuration. Time
each call including validation and publication, then check every output
against the CSV outside the timer. No random drivers or commits. The
table gives minimum / median / maximum mean ns per selected row.

| Lanes | Scalar dense | VM dense | Scalar reversed | VM reversed | VM buffer bytes |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 64 | 709 / 719 / 810 | 264 / 272 / 302 | 700 / 764 / 861 | 255 / 257 / 280 | 12,848 |
| 128 | 694 / 803 / 962 | 256 / 265 / 342 | 645 / 699 / 780 | 262 / 270 / 301 | 25,672 |
| 256 | 631 / 719 / 786 | 253 / 264 / 383 | 730 / 828 / 891 | 253 / 258 / 278 | 51,320 |
| 512 | 728 / 773 / 807 | 251 / 257 / 265 | 698 / 778 / 837 | 249 / 255 / 275 | 102,616 |
| 1,024 | 755 / 785 / 905 | 249 / 254 / 281 | 724 / 741 / 786 | 253 / 278 / 288 | 205,208 |

At 256 lanes, single observations for preparation and worker construction
were 24.6 and 4.1 µs for the VM, 5.7 and 5.4 µs for the scalar adapter.
Median dense throughput was 3.78 million rows/s for the VM and 1.39
million for the scalar adapter. The VM trades more scratch for typed
contiguous loops. Its 51,320 bytes include 20,504 register bytes, 22,560
gathered input bytes, 8,192 staged output bytes and 64 control bytes.
The scalar worker used 19,224 bytes. Timing ranges overlap across VM
widths, so this measurement establishes no default.

For block capacity B the fund worker reserves
$24 + 200B + 24 \lceil B/64 \rceil$ bytes of buffer payload. In general
each numeric vector uses B elements and each Boolean vector uses
$\lceil B/64 \rceil$ words. The control stack needs one more mask
than the maximum branch depth. Worker creation allocates fixed buffers
for scalars, vectors and control. Evaluation reuses them. The program
adds a jump index per instruction and one description per distinct column
and output. Preparation builds these once after emission and verification.

For N selected lanes, C columns and R roots, validation, gathering and
publication cost O((C + R)(N + 1)). Each visited instruction dispatches
once. Dense vector loops visit N lanes, partial loops scan mask words
and visit set bits, scalar operations run once and empty arms jump to
their closing marker. Faults shrink the remaining prefix. There is no
per-row replay. The combined probe peaked at 9,687,040 process working
set bytes including the harness and fixture. Allocator calls, isolated
peak memory and fault latency were not instrumented. M1.3.6 will extend
the width and failure comparisons and investigate allocation traffic.

### M1.3.6 verification

The [conformance tests](../../crates/millrace/tests/reference/conformance.rs)
run the same fund plan through the independent scalar adapter and the VM.
Debug and release each passed 69 tests. No kernel or economic rule
changed from [M1.3.5](https://github.com/lejmer/millrace/commit/9c31a6592dc9424538d20f12a99f55b06c9dce2d).
Run the following at the implementation revision.

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M1.3.6 cross-backend conformance and allocation probes"
cargo test --locked --workspace
cargo test --locked --release --workspace
cargo test --locked --release -p millrace --test reference measure_blocks -- --ignored --nocapture --test-threads=1
cargo bench --locked -p millrace --bench allocations
cargo tree --locked --workspace -e normal
```

- Partition 2,057 rows cycling the 13 CSV cases at capacities 1, 63, 64,
  65, 128, 256, 512 and 1,024. Check dense, partial, empty, single,
  reversed and repeated selections, including untouched output tails.
  Compare each backend with the CSV and then compare all outputs directly.
- Construct 54 additional cases by solving for the return that places the
  adjustment exactly at a lot boundary or half an öre to either side.
  Cover lot sizes 1, 2 and 7, boundaries 1, 2 and 9 and both venue states.
  Closing the venue preserves the signed adjustment.
- Select an overflowing open lot cost and an invalid closed lot size in
  both orders. Check first-fault identity, unchanged outputs and retry.
  Follow the cost expression to the original price and lot-size assumptions
  at revision 1. The closed venue skips the same overflowing multiplication.
  The [guard checks](../../crates/millrace/tests/reference/contracts.rs) also
  exercise active and inactive zero divisors at all five benchmark widths.

#### P09 allocation traffic

The [standalone probe](../../crates/millrace/tests/reference/allocations.rs)
uses the development dependency `stats_alloc` 0.1.10 around Rust's system
allocator. It runs without a test harness in a separate executable.
The measurement host used the [upstream release source](https://github.com/neoeinstein/stats_alloc/commit/be31f749696faab326bf18b5dd75eaf93010693d)
through a local Cargo path override because the registry was unreachable.
The repository locks the corresponding crates.io release.
The throughput binary and normal dependencies have no allocation counter.
Each backend and width gets one warm-up, 128 cycles of full, partial,
empty and sparse calls, then 64 cycles of last-lane rejection and sparse
retry. The two measured regions independently assert zero allocations,
reallocations, frees and byte traffic. All 6,400 measured calls across
the ten configurations passed. Dropping each program and worker balanced
the lifetime counters.

| Phase at 256 lanes | Allocations | Reallocations | Frees | Bytes requested | Bytes released | Live bytes added |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Scalar preparation | 5 | 1 | 2 | 840 | 296 | 544 |
| VM preparation | 30 | 11 | 22 | 9,096 | 6,544 | 2,552 |
| Scalar worker | 5 | 0 | 0 | 19,328 | 0 | 19,328 |
| VM worker | 7 | 0 | 0 | 51,480 | 0 | 51,480 |

Requested and released bytes include growth and shrinkage on reallocation.
Preparation excludes compiling the shared plan. Worker totals include
the boxed handle (104 scalar bytes or 160 VM bytes) plus the buffer payload.
Those payloads scale as $792 + 72B$ and $24 + 200B + 24 \lceil B/64 \rceil$
respectively for this plan at capacity $B$. The VM retains 205,368 bytes
per worker at 1,024 lanes. Fixed buffers cost more memory but remove
growth during repeated evaluation. These counts cover Rust global
allocator requests, excluding allocator metadata and OS internals.

#### P09 throughput and rejections

Rust 1.100.1, release profile, Windows x86-64 MSVC, Intel Core Ultra 9
275HX, one worker. The [timing probe](../../crates/millrace/tests/reference/fixture.rs)
uses the same 26,624 decisions as M1.3.5. Traverse them in dense order,
reverse order or by stepping 4,099 rows modulo 26,624. This stride visits
every row exactly once. No random drivers, compilation or economic commits
enter the timer. Verify every output against the CSV outside the timer.
For rejected work, force a lot-cost overflow in the last lane of each
dense call, check its identity and verify that no output changed. Count
26,624 attempted lanes per sweep. Each configuration runs one warm-up
and seven timed sweeps.

**Timing limitation.** An initial run overlapped workspace checks. A
second run after those checks took 56.19 seconds of wall time but only
6.08 seconds of process CPU time. Its peak process working set was
9,785,344 bytes including fixture data and the harness. Even the unchanged
scalar adapter varied substantially. These measurements include time
off CPU. Do not infer a kernel regression, speedup or default width from
them. The tables report the second run, rounded to the nearest unit.
Each triple is the minimum, median and maximum of seven sweep means.

Successful calls in ns per selected row, including validation and publication.

| Lanes | Scalar dense | VM dense | Scalar strided | VM strided |
| ---: | ---: | ---: | ---: | ---: |
| 64 | 29570 / 36604 / 42726 | 952 / 1257 / 1861 | 14576 / 20698 / 26657 | 561 / 826 / 1245 |
| 128 | 13762 / 17670 / 19965 | 492 / 942 / 1644 | 8334 / 14702 / 18870 | 466 / 774 / 1413 |
| 256 | 3026 / 5203 / 7914 | 485 / 551 / 959 | 8137 / 10193 / 14812 | 453 / 531 / 706 |
| 512 | 3626 / 6415 / 8317 | 411 / 432 / 551 | 1709 / 3913 / 7394 | 570 / 750 / 1261 |
| 1024 | 2650 / 3653 / 4601 | 476 / 577 / 704 | 1886 / 2873 / 4778 | 524 / 1183 / 1784 |

Reversed calls in ns per selected row and rejections in µs per failed call.

| Lanes | Scalar reversed | VM reversed | Scalar rejection | VM rejection |
| ---: | ---: | ---: | ---: | ---: |
| 64 | 32246 / 34328 / 40841 | 476 / 613 / 1104 | 84 / 141 / 204 | 69 / 124 / 197 |
| 128 | 12605 / 18103 / 25074 | 451 / 774 / 1528 | 616 / 791 / 1138 | 252 / 497 / 680 |
| 256 | 1127 / 1394 / 4791 | 420 / 457 / 623 | 874 / 1368 / 1569 | 378 / 639 / 946 |
| 512 | 4705 / 6520 / 7538 | 565 / 831 / 1891 | 1836 / 3964 / 4657 | 1577 / 2381 / 2705 |
| 1024 | 2261 / 4662 / 7037 | 421 / 529 / 811 | 6574 / 10299 / 19022 | 4532 / 5638 / 8582 |

At 256 lanes the second run recorded median dense throughput of 1.81
million VM rows/s and 0.19 million scalar rows/s. The first run recorded
1.03 and 0.63 million respectively. A third run after the allocation
probe recorded 0.63 and 0.45 million, with 6.70 CPU seconds over 20.82
seconds elapsed and a peak working set of 10,067,968 bytes. Single
preparation and worker creation
observations in the second run were 44.4 and 7.1 µs for the VM, 9.5 and
16.5 µs for the scalar adapter. The variation warrants an idle-host rerun
before tuning. The allocation counts and exact results are independent
of these wall-clock comparisons.

Repartitioning preserves selected decisions and diagnostics within one
worker call. M1.4 extends this check to whole activations.

### M1.4 verification

The [headless example](../../crates/millrace/examples/rebalance/main.rs)
runs all 13 decisions in three full blocks and a final single lane.
The runtime publishes one batch. The [previous revision](https://github.com/lejmer/millrace/commit/09ab13be962d72de68345c79b117423acb9e5472)
measured individual worker calls. This is the first baseline for complete
activations, with unchanged arithmetic and fund rules.

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M1.4 storage and atomic runtime activation"
cargo test --locked --workspace
cargo test --locked --release --workspace
cargo tree --locked -p millrace-runtime
cargo run --locked --release -p millrace --example rebalance
cargo test --locked --release -p millrace --test reference measure_activation -- --ignored --nocapture --test-threads=1
cargo bench --locked -p millrace --bench allocations
```

Debug and release each passed 74 tests. The runtime dependency tree
excludes the compiler and concrete backends. A separate example run with
`--input` used three new labels and just the nine input fields. A return
of 1/2,400,000 on the standard fund produced exactly half an öre. The
closed and open cases at 1/250 both produced 4,800 öre, with zero and
one submitted share respectively.

- [Conformance](../../crates/millrace/tests/reference/conformance.rs) checks
  both backends against 2,057 repeated fixture rows and 54 exact boundary
  cases at widths 1, 63, 64, 65, 128, 256, 512 and 1,024. It checks IDs,
  sequence and all three outputs for dense, reversed, repeated, empty,
  single and offset selections.
- [Runtime tests](../../crates/millrace/tests/reference/runtime.rs) force a
  lot-cost overflow in the last block. A failed first call leaves no
  result. After a successful call, dense and sparse failures preserve the
  previous IDs, outputs and sequence. Correcting the price and retrying
  commits once. Rebuilding the worker preserves the exact decisions.
- Two runs borrow the same preparation. Closing one run's venue changes
  only that run. Other checks cover column aliases, Boolean outputs,
  invalid rows, capacity and population shape. M1 retains the latest
  batch only. Durable replay, time and settlement remain in M2.

#### P09 activation cost

Let N be population size, A selected positions, C logical capacity, B
worker width, I distinct input columns and R output roots. Startup binds
columns by ID and checks instance uniqueness in O(N) for increasing IDs.
Otherwise it sorts a temporary copy in O(N log N) time and O(N) space.
The binding tables take O(I) space and logarithmic lookup per binding.
Each run initialises two result buffers in O(C × (R + 1)) time and space
and creates one worker. The immutable plan and program are shared.

For K = ceil(A / B) calls, the runtime adds O(I + K × R + A) work to
kernel evaluation. It builds input views once, lends output slices by
block and copies the selected IDs. Sparse activation does not scan N.
Publication swaps buffers in constant time. The extra buffer keeps the
previous result readable on rejection without copying it back. On this
host the fund's IDs and inputs occupy 81 bytes per row and both result
buffers together occupy 80 bytes per capacity slot, excluding metadata
and worker scratch. Resetting scratch can temporarily hold two workers.

#### Release observations

Rust 1.100.1, x86-64 Windows MSVC, Intel Core Ultra 9 275HX, one worker
at B = 256 and C = 1,025. Cycle the fixture deterministically with no
random draws. Use the first 1,025 rows for dense activation and 17 rows
at stride 61 for sparse activation. For rejection, select 1,024 valid
rows and one overflowing final row. Time only activation and check the
answers or error and sequence outside the timer. After one warm-up sweep,
report minimum / median / maximum of seven sweep means in µs per call.
Each sweep contains four calls for dense or failed work and 128 for sparse.

| Backend | N | Dense | Sparse | Failed |
| --- | ---: | ---: | ---: | ---: |
| Scalar | 1,026 | 937 / 943 / 4,227 | 15.6 / 42.7 / 71.0 | 1,008 / 1,119 / 4,038 |
| Scalar | 65,536 | 1,661 / 4,182 / 5,999 | 16.1 / 65.7 / 76.3 | 933 / 995 / 4,099 |
| VM | 1,026 | 448 / 1,936 / 2,461 | 7.1 / 18.3 / 49.3 | 396 / 1,977 / 2,314 |
| VM | 65,536 | 401 / 1,510 / 2,131 | 7.2 / 25.7 / 89.1 | 425 / 609 / 1,747 |

Single preparation observations were 18.6 µs scalar and 83.9 µs VM.
Starting runs from prebuilt inputs took 107.5 and 78.9 µs scalar,
107.3 and 89.0 µs VM in increasing N order. The test process used
0.27 CPU seconds over 0.83 seconds elapsed with an observed peak working
set of 14,602,240 bytes including fixtures and expected results.
Timing variation is too large to rank the backends or infer a population
effect. Per-call tail latency and isolated peak scratch remain unmeasured.

#### Allocation checks

The [allocation probe](../../crates/millrace/tests/reference/allocations.rs)
uses the same separate executable and local dependency override as M1.3.6.
For each backend at widths 64 and 256 it tests (N, C) of (4B + 2, 4B + 1),
(65,536, 4B + 1) and (65,536, 17). After one warm-up, 32 cycles of dense,
reordered sparse, rejected sparse and retry gave 1,536 calls including
384 failures. Allocation, reallocation, free and byte counters all stayed
at zero during those calls. This also checks the pinned toolchain's reuse
of cleared view vectors across borrows.

At N = 65,536, starting a run from owned inputs requested the following
bytes. Scalar made 21 allocations and the VM 23. Both freed 472 bytes in
two calls with no reallocations. Smaller populations also incurred eight
shrinks when converting the fixture's overallocated vectors to boxed slices.

| B | C | Scalar bytes | VM bytes |
| ---: | ---: | ---: | ---: |
| 64 | 17 | 8,168 | 15,672 |
| 64 | 257 | 27,368 | 34,872 |
| 256 | 17 | 21,992 | 54,144 |
| 256 | 1,025 | 102,632 | 134,784 |

### M1.5 verification

The [fund example](../../crates/millrace/examples/rebalance/main.rs) now
supports inspection of a zero-based result position and a machine-readable
[decision format](../design/results.md). This completes M1. To reproduce the
checks at the implementation revision, run the following.

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M1.5 versioned results and decision explanations"
cargo test --locked --workspace
cargo test --locked --release --workspace
cargo tree --locked -p millrace-protocol
cargo run --locked --release -p millrace --example rebalance
cargo run --locked --release -p millrace --example rebalance -- --explain 6
cargo run --locked --release -p millrace --example rebalance -- --explain 7 --json
cargo run --locked --release -p millrace --example rebalance -- --explain 8
cargo test --locked --release -p millrace --test reference measure_population -- --ignored --nocapture --test-threads=1
cargo test --locked --release -p millrace --test reference measure_observation -- --ignored --nocapture --test-threads=1
cargo bench --locked -p millrace --bench allocations
```

Debug and release each passed 78 tests. The example also built from a
clean copy of the source tree with an empty target directory, cached
dependencies and the same local `stats_alloc` override as M1.3.6. A
Python JSON reader checked all 13 decisions against the fixture, resolved
operand references, verified guard paths and checked a new half-öre case.
Three invalid argument or position requests failed with no JSON on stdout.
A fresh registry download was not tested.

[Projection tests](../../crates/millrace/tests/reference/projection.rs)
compare the VM and independent adapter through the runtime at widths
1, 3 and 64. Both produce the same owned evidence for reordered and
repeated rows. For the SEK 48 adjustment, positions 6, 7 and 8 give
the following decisions.

| Case | Guard | Realised lot calculation | Submitted shares |
| --- | --- | --- | ---: |
| One share | True | 4,800 / 2,500 = 48/25 lots, floor to 1 | 1 |
| Closed | False | Select zero without using price or evaluating lot cost | 0 |
| Two shares | True | 4,800 / 5,000 = 24/25 lots, floor to 0 | 0 |

The tests check the source expression and root separately, effective
premise revisions, exact values and branch uses. The closed case also
succeeds with a cost that would overflow. Editing inputs, failing in the
last block and rebuilding scratch leave the previous explanation intact.
The next successful activation uses the changed venue with the same plan.
Version errors, no commit and empty results have distinct outcomes.

#### P09 evidence retention and replay

[Storage](../../crates/millrace-storage/src/population.rs) reserves one
snapshot per run. For D distinct input columns and capacity C, building
its sorted ID index and buffers costs O(D log D + CD). Each successful
activation gathers A selected positions per column after validation.
A failure adds no snapshot copies. The fund stores 73C additional bytes
plus column descriptors, independent of how many times it activates.
Together with the M1.4 result buffers and population this gives 81N + 153C
bytes before descriptors and worker scratch. This cost preserves the
exact pre-edit evidence for any position without storing a trace per row.

The snapshot touches seven fields per selected row. At A = 17 this adds
119 value reads and 1,241 bytes copied. Including the existing publication
of IDs and three outputs adds another 680 bytes. At one million dense
rows those copies total 113 MB. These are logical payload counts from
the slice lengths, excluding kernel scratch, cache traffic and internal
copies. The sparse selection uses 17 machine words on the stack.

For I input bindings, S steps and R roots, borrowing the projection
checks access in O(I) and enumerates its columns in O(R).
[Replay](../../crates/millrace-expression-evaluator/src/replay.rs) and
source mapping use O(I + S + R) space and O(I log(D + 1) + I + S + R)
work for one position, independent of population size. Each realised
step runs once. Export streams the realised graph in linear output size.
Only the caller retains exported decisions. The runtime depends on
neither the protocol nor the evaluator.

#### Release scaling

The [population probe](../../crates/millrace/tests/reference/scale.rs) ran
on an Intel Core Ultra 9 275HX with Rust 1.100.1, x86-64 Windows MSVC,
release profile and one VM worker. Apply the same `measure_population`
test to [M1.4](https://github.com/lejmer/millrace/commit/6a8744534eb1002775ff80eaa4bb098f5deb36e0)
for the baseline. Both runs cycle the same 13 fixture rows deterministically
with no random drivers. Compile one plan, prepare once per width, then
start a separate run per N with C = N. Exclude fixture generation, startup
and checks from activation timing. Each sweep checks every returned ID
and value from its last call against the independent fixture.

Time dense selections of N and sparse selections of 17 rows from N − 1
at stride −59, including construction and per-call scratch reset. Use
one warm-up sweep and five timed sweeps. Each sweep has 256 sparse
calls or max(1, 10,000 / N) dense calls. Report min / median / max of
sweep means per call, with the M1.4 dense median for comparison.
Throughput uses the M1.5 median in millions of rows per second.

| Width | N | M1.4 ms | M1.5 dense ms | M rows/s | M1.5 sparse µs |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 64 | 1,000 | 0.45 | 0.40 / 0.41 / 2.28 | 2.42 | 7.37 / 7.43 / 7.45 |
| 64 | 10,000 | 4.25 | 4.09 / 4.14 / 20.63 | 2.42 | 7.31 / 7.34 / 7.39 |
| 64 | 100,000 | 179.94 | 47.64 / 52.50 / 57.51 | 1.90 | 7.61 / 7.65 / 7.79 |
| 64 | 1,000,000 | 563.52 | 549.02 / 884.62 / 1047.53 | 1.13 | 7.43 / 7.63 / 7.78 |
| 256 | 1,000 | 0.42 | 0.41 / 0.62 / 2.88 | 1.60 | 7.59 / 7.61 / 7.63 |
| 256 | 10,000 | 5.16 | 4.19 / 4.48 / 61.71 | 2.23 | 8.18 / 8.48 / 9.26 |
| 256 | 100,000 | 194.80 | 102.71 / 120.75 / 177.47 | 0.83 | 7.59 / 7.60 / 8.76 |
| 256 | 1,000,000 | 572.90 | 479.40 / 609.48 / 693.77 | 1.64 | 7.64 / 7.79 / 10.42 |
| 1024 | 1,000 | 0.42 | 0.41 / 0.73 / 0.79 | 1.36 | 7.67 / 7.69 / 10.73 |
| 1024 | 10,000 | 4.06 | 4.22 / 8.06 / 11.34 | 1.24 | 7.56 / 7.72 / 8.01 |
| 1024 | 100,000 | 172.17 | 47.36 / 50.85 / 63.27 | 1.97 | 7.74 / 7.92 / 9.96 |
| 1024 | 1,000,000 | 587.49 | 507.69 / 578.55 / 610.00 | 1.73 | 7.66 / 7.68 / 7.71 |

Worker scratch was 12,848 / 51,320 / 205,208 bytes for widths 64 / 256 /
1,024. Single startup observations at one million rows were 78.5 / 107.3 /
225.0 ms including ownership transfer of the prebuilt inputs. Peak process
working sets including fixtures and expected results were 223,285,248
bytes for M1.4 and 296,034,304 for M1.5. The increase is consistent
with the extra 73 MB of evidence at C = 1,000,000.

The 64-lane million-row median rose from 564 to 885 ms. The same
configuration ranged from 549 to 1,048 ms, and an earlier snapshot
implementation measured 450 to 1,430 ms. Across the complete probe the
baseline consumed 10.08 CPU seconds in 18.53 elapsed and the final run
9.98 in 16.22. The snapshot adds known memory traffic. Wall-clock
variation prevents isolating its latency cost or choosing a preferred
width. Retain the bounded snapshot for correct replay after edits and
repeat on an idle host before tuning. No speedup claim follows.

#### Observation and allocations

At N = C = 65,536 and width 256, one warm-up followed by 1,000 individual
calls gave the following median / p99 / maximum times in microseconds.
View creation plus enumeration of three output descriptors measured
0.1 / 0.1 / 134.3 µs, near the clock resolution for most calls. Explanation
includes dropping the decision. Export reuses an in-memory byte vector
and excludes terminal, file and network I/O.

| Position | Explanation µs | JSON export µs | JSON bytes |
| ---: | ---: | ---: | ---: |
| 6 | 2.7 / 3.0 / 16.7 | 6.1 / 30.5 / 4,077.9 | 4,676 |
| 7 | 2.4 / 11.9 / 939.4 | 4.9 / 17.2 / 421.9 | 3,773 |
| 8 | 2.2 / 3.8 / 22.8 | 6.1 / 17.7 / 4,850.0 | 4,676 |

The [standalone allocation probe](../../crates/millrace/tests/reference/allocations.rs)
repeated M1.4's 1,536 activations including 384 rejections with zero
allocation, reallocation, free or byte traffic after warm-up. At N =
65,536, width 256 and C = 1,025, VM startup requested 209,889 bytes
in 31 allocations. Scalar requested 177,737 in 29. Both released 472
bytes in two frees. The eight extra allocations over M1.4 account for
73C + 280 bytes. Reducing C to 17 reduced VM startup to 55,665 bytes.

Borrowing the projection allocated nothing. Each inspected decision
requested 3,576 bytes in six allocations, freed 792 bytes in three
temporary buffers and retained 2,784 bytes in three vectors until drop.
No reallocations were needed. Each set of 128 exports to a warmed buffer
had zero allocator traffic. These counts exclude construction of the
output buffer. Observation has no dedicated process peak measurement.

## M2. Transactions, time and replay

Start with the [C7 settlement](../design/graph.md) in one currency. Use a
single worker, exact logical times and a fixed topology. Model the ledger,
scheduler, checker and disclosure rule through the same frontend and plan
boundary used in M1.

1. **M2.1 complete.** Order events by economic time and batch. Give occurrences
   and deliveries distinct identities. Stage due observations in authorised
   inboxes. Resolve conflicts using declared policy.
2. **M2.2 complete.** Commit the buyer debit, fund credit and claim discharge atomically.
   Exercise duplicate delivery, insufficient funds, simultaneous withdrawals
   and a failure after staging. Verify balances, pending claims and queue
   position across retry.
3. **M2.2.1 complete.** Meet the [storage and cost contracts](../design/storage.md).
   Close the performance gaps in M2.2 before defining durable state.
4. **M2.3 complete.** Add a manifest, checkpoint at a commit boundary and a trace comparison
   that reports the first divergent event. Restore with a freshly prepared
   backend and an empty workspace. Expose a recipient view and a separate
   privileged trace.
5. **M2.4 complete.** Schedule the [funding example](../design/execution.md) using its known
   15:58 trigger as a **declared external event**. This isolates delivery,
   priority and replay. Continuous detection of that trigger comes later.
6. **[End-of-M2 architecture review](../reviews/m2.md) complete.** The
   assessment includes [failure and scaling probes](../reviews/m2-probes.md).
   [All six corrections](#m2-architecture-review) have been reassessed.

| Case | Expected observation |
| --- | --- |
| C7 settles before the check, or at 16:00 in the preceding batch | SEK 0 shortfall |
| C7 settles after the check, including reversed same-time priority | SEK 40 shortfall |
| Delay only the notice | Checker result unchanged. No early disclosure to the policy. |
| Offer delivery delays of one minute, two minutes, then two minutes with a later check batch | Shortfalls of SEK 0, 40 and 0 respectively |
| Restore after request creation and before approval | One loan, one C7 settlement and the same remaining committed trace |

**M2 exit.** Permuting queue insertion and kernel-block order preserves the
outcomes. Retry cannot duplicate a payment. Show the first divergence when
priority changes. Include the sparse settlement and checkpoint measurements.

### M2.1 verification

The [calendar compiler](../../crates/millrace-type-checker/src/schedule.rs)
and [event queue](../../crates/millrace-runtime/src/queue.rs) implement the
first step for predeclared external events. The [original C7 timing fixture](https://github.com/lejmer/millrace/blob/f22d734292c69c819ced11c1875efd18090dcffc/crates/millrace/examples/settlement/scenario.rs)
compiled a schedule and a numerical shortfall expression from one Rust
model. It supplied balances of SEK 60 and SEK 110 and passed the latest
previously committed report and amount due to the VM. [M2.2](#m22-verification)
replaced those reports with postings and conditional disclosure.

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M2.1 scheduled deliveries and authorised inboxes"
cargo run --locked --release -p millrace --example settlement
cargo test --locked -p millrace --test schedule
cargo test --locked --workspace
cargo test --locked --release --workspace
cargo tree --locked -p millrace-runtime
cargo bench --locked -p millrace --bench schedule
cargo bench --locked -p millrace --bench allocations
```

Debug and release each passed 86 tests. The eight [schedule checks](../../crates/millrace/tests/schedule.rs)
cover the following cases.

- A balance reported before the check, including the preceding 16:00
  batch, gives zero shortfall. In the same batch, a later 16:00 batch
  or at 16:01, it gives SEK 40. Moving the policy notice from 16:02
  to 17:00 leaves all five results unchanged.
- Deliver one occurrence separately to two recipients. Verify exact
  availability, no cross-inbox access, isolation of runs, inclusive
  horizon, and unchanged cursor, sequence and history after dropping
  an attempt. Commit the retry once.
- Reverse insertion order, preserve equal-valued distinct messages,
  reject duplicate IDs and ambiguous scalar or ranked deliveries.
  Check the explicit winner against both the staged and committed
  views, including a lower-priority competitor with a smaller ID.
- Compare direct semantic IR and builder errors for incompatible
  currencies. Reject unknown references, unauthorised sources and
  premature delivery. Exercise the empty calendar and maximum instant.

#### P09 fixed calendar baseline

[M1.5](https://github.com/lejmer/millrace/commit/3f2c5e5727db3b1fa6e49899f6a04484925790da)
had no event queue. This is the first baseline. For Q scheduled deliveries
the compiler looks up inboxes, occurrences and source permissions in
ordered sets and maps. It sorts Q resolved uses, checks structural
identities and builds an inbox index. For model tables proportional to Q
this takes O(Q log Q) time and O(Q) additional space. The immutable plan
retains a delivery record per use plus one offset per admitted message.
Each run borrows the plan and adds a 40-byte queue handle on this host.

Staging visits the A due entries and at most one later entry. Looking up
one due inbox uses O(log(A + 1)) comparisons. Commit and abort take
constant work. Locating the committed history slice for one address
uses O(log(Q + 1)) comparisons before iterating its visible entries.
The cursor and shared index avoid copying messages or scanning other
inboxes. This representation requires a new plan for an edited calendar.

The [release probe](../../crates/millrace/benches/schedule.rs) used Rust
1.100.1, x86-64 Windows MSVC, Intel Core Ultra 9 275HX, one worker and
the M1.3.6 local `stats_alloc` source override. It builds deterministic
claim references in reverse time order, two batches per second and one
collecting inbox. Compilation starts from prebuilt IR. Each timed run
creates a fresh queue and stages, reads and commits either the first
batch or all work. A full sweep drains one million deliveries over
1,000,000 / Q runs. First-batch sweeps start 100,000 queues. After a
warm-up run the table shows minimum / median / maximum of seven sweep
means in ns per batch. Compilation times are single observations.

| Q | Messages per batch | Compile ms | Full drain ns/batch | First batch ns |
| ---: | ---: | ---: | ---: | ---: |
| 1,000 | 1 | 0.220 | 5.56 / 6.00 / 6.52 | 12.34 / 12.62 / 14.59 |
| 1,000 | 32 | 0.155 | 29.49 / 31.33 / 41.77 | 26.43 / 30.54 / 34.73 |
| 10,000 | 1 | 0.930 | 6.63 / 6.86 / 7.09 | 12.47 / 12.56 / 14.17 |
| 10,000 | 32 | 1.325 | 38.21 / 39.50 / 40.10 | 26.50 / 28.51 / 43.91 |
| 100,000 | 1 | 13.178 | 6.34 / 6.85 / 7.31 | 7.19 / 7.32 / 7.74 |
| 100,000 | 32 | 16.487 | 53.70 / 62.35 / 123.09 | 28.64 / 41.74 / 49.55 |

Each compilation made four allocations requesting 208Q bytes and freed
104Q bytes in two calls. There were no reallocations for these collecting
inboxes. The largest plan retained 10,400,000 bytes. Peak process working
set including authoring data was 43,630,592 bytes. The process used 1.39
CPU seconds. Both timed regions and the separate abort, retry and history
checks recorded zero allocator traffic. The M1 allocation probe also
passed unchanged. The measurements isolate scheduling. Ledger posting,
dynamic insertion, checkpoint size, restore latency and single-batch
tail latency remain unmeasured.

### M2.2 verification

The [C7 model](../../crates/millrace/examples/settlement/scenario.rs)
now declares the ledger, settlement request and conditional notice.
[Accounting](../../crates/millrace-accounting/src/ledger.rs) reconciles
the proposed changes. The [runtime](../../crates/millrace-runtime/src/settlement.rs)
owns the commit. The five deadline cases and both notice delays still
give the M2.1 shortfalls. Every case finishes with SEK 30 for the buyer,
SEK 110 for the fund and zero outstanding. The transfer preserves cash
and each party's cash adjusted for the claim.

The [settlement tests](../../crates/millrace/tests/settlement.rs) cover
these additional cases.

- Abort a staged payment, retry and deliver the same occurrence twice.
  Later requests before and after disclosure leave one payment and one
  notice. Abandon and restage the notice without losing it.
- Refuse a payment short by one minor unit. Leave the claim open and
  issue no notice. Reverse priority on SEK 70 and SEK 50 withdrawals
  against SEK 100 to leave SEK 30 and SEK 50 respectively. Reordering
  declarations preserves the plan. Tied or missing priorities fail.
- Sum incoming transfers. Refuse to spend them until a later batch at
  the same second. Merge two issued notices with an external request.
- Allow offsetting entries when the final balance fits. Force overflow
  on the last account after staging other entries. Check two attempts with
  unchanged balances, outstanding claims, pending notice, latest result,
  sequence and queue position. Reject an immediate notice on payment.
- Reject invalid claims, forged deliveries and inconsistent plan layouts.
  Check reader authority and isolation between runs.

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M2.2 atomic claim settlement and conditional notices"
cargo run --locked --release -p millrace --example settlement
cargo test --locked -p millrace --test schedule --test settlement
cargo test --locked --workspace
cargo test --locked --release --workspace
cargo test --locked --release -p millrace --test bytecode --test reference -- --ignored --test-threads=1
cargo tree --locked -p millrace-runtime
cargo bench --locked -p millrace --bench settlement
cargo bench --locked -p millrace --bench allocations
```

Debug and release each passed 95 tests. The nine opt-in release
measurements also passed separately. The M1 allocation probe still
recorded zero warm and retry traffic.

#### P09 sparse settlement baseline

[M2.1](https://github.com/lejmer/millrace/commit/f22d734292c69c819ced11c1875efd18090dcffc)
had no ledger. The [release probe](../../crates/millrace/benches/settlement.rs)
uses the same host, toolchain, allocator override and single worker as
the calendar baseline. Each run starts with 1,024 claims and 1,024
scheduled requests, one per second. Each moves one minor unit from the
first to the last account. Only the unrelated account count changes.
Each sweep verifies the payment identity, result, two affected rows,
final balances, discharges, sequence and empty queue. The retry sweep
also stages, reads and abandons each batch once before committing it.

Validation starts from prebuilt IR. Lowering includes dropping the
validated selection. These are single observations. Setup is median
run construction time for the ordinary sweeps. The last two columns
show minimum / median / maximum sweep means over seven fresh runs
after warm-up, excluding construction and final state checks.

| Accounts | Validate ms | Lower ms | Setup µs | Commit including stage ns | Abort then retry ns |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1,000 | 0.135 | 0.166 | 0.9 | 33.40 / 36.52 / 39.84 | 59.28 / 63.48 / 67.48 |
| 10,000 | 0.194 | 0.236 | 3.1 | 30.86 / 30.96 / 30.96 | 56.84 / 57.91 / 63.18 |
| 100,000 | 0.958 | 1.523 | 249.4 | 31.93 / 33.50 / 35.64 | 57.62 / 59.77 / 63.18 |
| 1,000,000 | 12.182 | 17.467 | 2,056.3 | 30.96 / 31.74 / 37.79 | 59.57 / 64.16 / 70.31 |

For N accounts with this fixed calendar and claim table the plan retains
32N + 245,760 heap bytes. Compilation made eight allocations, one
reallocation and three frees. At one million accounts it requested
32,409,600 bytes and freed 163,840. A run allocated 8N + 24,680 bytes
in six calls at startup. The timed loops recorded zero allocator traffic.
Peak observed process working set including authoring data was 111,685,632
bytes and CPU time was 0.188 seconds.

Validation visits all opening balances and resolves references in ordered
maps. Lowering copies account rows once and resolves slots by binary search.
With fixed request and claim counts, construction scales linearly in N.
Each measured transfer reads the payer's opening cash, reconciles two
rows and writes 16 bytes of balances plus one claim timestamp. It copies
no population snapshot. The affected row count measures the write set.
Hardware memory accesses were not instrumented.

For R due requests with P payments, posting takes O(R + P log(P + 1))
work. Scratch scales with the maximum batch. The original M2.2 runtime
reserved a heap and two publication buffers bounded by the number H of
notice declarations. Each issued notice and each due notice cost
O(log(H + 1)) heap work, including restoring staged deliveries for retry.
That design traded startup space for allocation-free publication. The probe
isolates repeated payments on two hot accounts. It excludes notices,
VM checks, cold random access, rejected payments, individual tail latency
and checkpoint costs. Durable replay remains in M2.3.

### M2.2.1 Storage and computational costs

M2.2 demonstrated atomic settlement. Its sparse benchmark varied the
account count with two hot accounts, no notices and 1,024 claims.
The [storage contract](../design/storage.md) extends AR05 and P01–P09 to
cover variation in the other dimensions of work and private storage.

| Step | Scope | Acceptance |
| --- | --- | --- |
| M2.2.1a complete | Define ownership, operation costs and baselines | Measure inactive claims, notice density, queue depth, batch width, affected accounts and simultaneous runs. Verify economic results and abort behaviour. |
| M2.2.1b complete | Compact plan tables and separate initial conditions | Bind different openings to one compatible plan. Reject mismatches and index overflow. Compare retained bytes, validation traffic and lookup costs. |
| M2.2.1c complete | Conditional scheduling | Remove full per-declaration message reservations. Preserve actual occurrence, inbox authority, ordering and abort semantics. Define how future dynamic events join the due set. |
| M2.2.1d complete | Ledger and transaction scratch | Compare grouped and sparse posting costs. Check mixed acceptance, conservation, overflow and rollback without population scans. |
| M2.2.1e complete | Numerical representations and observation | Review Expression IR, plan inputs, bytecode, VM, population and evidence. Measure repeated deadline checks including input binding and publication. |
| M2.2.1f complete | Branch and restore boundaries | Identify shared, private, reconstructible and durable state. Specify invalidation, branch isolation and clean-scratch tests for M2.3. |
| M2.2.1g complete | Comparative verification | Compare equivalent workloads across revisions. Record remaining costs, investigate regressions and verify exact outcomes before M2.3. |

#### M2.2.1a verification

```sh
git log -1 --format=%H --fixed-strings --grep="Establish M2.2.1a storage contracts and settlement scaling baselines"
cargo bench --locked -p millrace --bench storage
cargo test --locked --workspace
cargo test --locked --release --workspace
```

The [release baseline](../benchmarks/storage.md) covers ten cases from
1,000 to 1,000,000 claims plus three cases with eight simultaneous runs
on one worker. All audit and timed drains recorded zero allocator traffic.
The benchmark exposes the costs of notice reservation, temporary identity
sets during validation and maximum batch width. The engine is unchanged.
Both workspace profiles passed 95 tests, with the nine opt-in release
measurements run separately.

#### M2.2.1b verification

The [compact plan](../design/storage.md#settlement-layout-in-m221b) separates
initial cash from the ledger schema. Bind authored or alternate openings
to a plan, then start independent runs from each checked binding.
The [C7 example](../../crates/millrace/examples/settlement/scenario.rs) and
[settlement suite](../../crates/millrace/tests/settlement.rs) exercise this
path. A repeated request that succeeds after an earlier refusal retains
the exact successful delivery instant. Tests cover invalid openings, slot
bounds, malformed tables and deterministic notice collision diagnostics.

```sh
git log -1 --format=%H --fixed-strings --grep="Compact M2.2.1b settlement plans and bind reusable opening balances"
cargo run --locked --release -p millrace --example settlement
cargo test --locked --workspace
cargo test --locked --release --workspace
cargo test --locked --release -p millrace --test bytecode --test reference -- --ignored --test-threads=1
cargo bench --locked -p millrace --bench storage
cargo bench --locked -p millrace --bench settlement
cargo bench --locked -p millrace --bench allocations
```

Debug and release each passed 102 tests. The nine opt-in release checks
passed separately. The [release comparison](../benchmarks/compact-settlement.md)
covers the original 33 configurations and three with shuffled notice IDs.
One million scheduled claims without notices take 152 MB shared and
4 MB private with two accounts. The extra initial binding pass and
the remaining 288 bytes per declared notice per run are reported
separately. M2.2.1c replaces those reservations.

#### M2.2.1c verification

Lowering orders conditional routes once. Each run tracks issued slots
and the pending minimum. Attempts leave both intact until commit.
`SettlementRun::latest` and `SettlementAttempt::commit` return borrowed
batch views. Settlement inboxes yield delivery values on demand. The
fixed calendar API retains its slice access. The [storage contract](../design/storage.md#joining-dynamic-work)
defines the integration point for future dynamic events.

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M2.2.1c conditional scheduling with shared routes and per-run activation bits"
cargo run --locked --release -p millrace --example settlement
cargo test --locked --workspace
cargo test --locked --release --workspace
cargo test --locked --release -p millrace --test bytecode --test reference -- --ignored --test-threads=1
cargo test --locked --release -p millrace-runtime compare_notice_indexes -- --ignored --nocapture
cargo bench --locked -p millrace --bench storage
cargo bench --locked -p millrace --bench settlement
cargo bench --locked -p millrace --bench schedule
cargo bench --locked -p millrace --bench allocations
```

Debug and release each passed 104 tests. The nine opt-in checks and
the isolated index comparison passed separately. The [42 release
configurations](../benchmarks/conditional-scheduling.md) include inactive
gaps, simultaneous unordered deliveries and repeated aborts. At one
million serial claims, private allocations fell from 292,000,120 to
4,127,120 bytes. No staging, read, retry or publication allocated.
Lowering an unordered million-notice burst cost an extra 59 ms in the
measured run.

#### M2.2.1d verification

The plan bounds decision capacity by request count and payment capacity
by distinct claims due together. The ledger groups accepted postings
by account when a direct index fits the batch bound. Other runs sort only
accepted deltas. Both paths check conservation and final balances before
publishing. The privileged `outcomes()` iterator reconstructs stable
identities from committed statuses and the corresponding request range.

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M2.2.1d bounded posting groups and compact settlement decisions"
cargo run --locked --release -p millrace --example settlement
cargo test --locked --workspace
cargo test --locked --release --workspace
cargo test --locked --release -p millrace --test bytecode --test reference -- --ignored --test-threads=1
cargo test --locked --release -p millrace-runtime compare_notice_indexes -- --ignored
cargo bench --locked -p millrace --bench storage
cargo bench --locked -p millrace --bench settlement
cargo bench --locked -p millrace --bench allocations
```

Debug and release each passed 109 tests. All ten opt-in checks passed
separately. The [release comparison](../benchmarks/posting-scratch.md)
covers 57 configurations plus forced sorting and repeated overflow.
For one million simultaneous payments the private heap fell from 108
to 6 MB between two accounts and from 116 to 38 MB for distinct payees.
The grouped index adds one setup allocation compared with M2.2.1c.
Repeated work including failure and retry had zero allocator traffic.

#### M2.2.1e verification

The C7 host binds the numerical run once. Each deadline loads the two
authorised values and stages the check with the settlement attempt.
Commit publishes both results. A failed or discarded attempt leaves
the previous evidence available and the same settlement ready to retry.
The VM borrows input descriptors from the plan and omits the skip table
for straight-line code. One committed snapshot holds the selected IDs.

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M2.2.1e reusable numerical checks and atomic settlement publication"
cargo run --locked --release -p millrace --example settlement
cargo test --locked --workspace
cargo test --locked --release --workspace
cargo test --locked --release -p millrace --test bytecode --test reference -- --ignored --test-threads=1
cargo test --locked --release -p millrace-runtime compare_notice_indexes -- --ignored
cargo bench --locked -p millrace --bench deadlines
cargo bench --locked -p millrace --bench allocations
```

Debug and release each passed 110 tests. All ten opt-in checks passed
separately. The [release comparison](../benchmarks/numerical-storage.md)
covers fresh and reused runs, failure and retry, dense and sparse
execution, evidence and export. Reuse avoids allocator traffic during
100,000 checks on both revisions. Removing the second ID buffer saves
8 bytes per reserved result position, including unused capacity.

#### M2.2.1f and M2.2.1g verification

The [restore contract](../design/restore.md) separates private state,
pinned history, derived indexes and scratch. The [boundary test](../../crates/millrace/tests/settlement/boundary.rs)
uses the authored calendar and successful delivery identities to predict
pending work at each commit and after each abandonment. It covers a
refused payment, a successful retry and two notice batches in one second.
The [branch probe](../../crates/millrace/benches/branches.rs) compares
contiguous balances and two page sizes under a live parent. It adds
no new runtime storage path.

```sh
git log -1 --format=%H --fixed-strings --grep="Complete M2.2.1f and M2.2.1g with restore boundaries and matched storage measurements"
cargo test --locked --workspace
cargo test --locked --release --workspace
cargo test --locked --release -p millrace --test bytecode --test reference -- --ignored --test-threads=1
cargo test --locked --release -p millrace-runtime compare_notice_indexes -- --ignored
cargo run --locked --release -p millrace --example settlement
cargo bench --locked -p millrace --bench storage
cargo bench --locked -p millrace --bench branches
```

Debug and release each passed 111 tests. All ten opt-in checks passed.
The [matched release comparison](../benchmarks/review.md) covers 33
configurations on both revisions and all 57 current storage cases,
plus calendar, account, deadline, fund and evidence measurements.
At one million pending notices, private run heap fell from 312.00 to
4.13 MB. Each timed drain read all outcomes and notices. No repeated
settlement or retry allocated. The comparison records remaining costs
and the additional commands needed to reproduce the measurements.

### M2.3 Checkpoints and trace comparison

The [runtime](../../crates/millrace-runtime/src/replay.rs) reconstructs the
fixed calendar from checked opening data and a sealed prefix. It records
host edits, joint checks and independent numerical activations in a
bounded journal. The [format](../design/restore.md#checkpoint-format-v1)
pins the experiment revisions, selected plans and initial data. Recovery
is private until all checks pass. Siblings share the checkpoint and keep
independent state. The [comparison](../../crates/millrace-runtime/src/replay/trace.rs)
distinguishes an intended change in priority from its first changed
payment. The host can lend a reader-scoped view without the trace.

#### M2.3 verification

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M2.3 durable checkpoints, isolated replay and first-divergence traces"
cargo run --locked --release -p millrace --example replay -- save target/c7.mrcp
cargo run --locked --release -p millrace --example replay -- resume target/c7.mrcp
cargo test --locked --workspace
cargo test --locked --release --workspace
cargo test --locked --release -p millrace --test bytecode --test reference -- --ignored --test-threads=1
cargo test --locked --release -p millrace-runtime compare_notice_indexes -- --ignored
cargo bench --locked -p millrace --bench storage -- checkpoints
cargo bench --locked -p millrace --bench deadlines
```

Debug and release each passed 119 tests, plus ten opt-in checks.
The [C7 tests](../../crates/millrace/tests/replay.rs) recreate plans at a
different width after every possible cut in three schedules. Two separate
processes also saved at (16:00, 0) and resumed at (16:00, 1) with a
single policy delivery. The [settlement tests](../../crates/millrace/tests/settlement/boundary.rs)
cover refusal, delayed success, mixed batches and priority reversal.
The [fund test](../../crates/millrace/tests/reference/runtime.rs) checks
repeated rows, independent activations, edited inputs, overflow,
empty publication and a fresh scalar or VM worker.
See the [release measurements](../benchmarks/checkpoints.md) for recording,
capture, load, index reconstruction and continuation.

### M2.4 verification

The [funding example](../../crates/millrace/examples/funding/main.rs)
uses [scheduled offers](../design/execution.md#scheduled-advances-in-m24).
With a one-minute delay the fund borrows SEK 40 before the deadline.
With a two-minute delay the checker still sees SEK 60 in batch 1.
Moving the check to batch 2 lets it see SEK 100. In all three cases
the fund ends with SEK 150 cash and SEK 40 debt. The buyer and lender
hold SEK 30 and SEK 60 respectively.

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M2.4 scheduled funding, atomic draws and recovery before approval"
cargo run --locked --release -p millrace --example funding
cargo test --locked --workspace
cargo test --locked --release --workspace
cargo test --locked --release -p millrace --test bytecode --test reference -- --ignored --test-threads=1
cargo test --locked --release -p millrace-runtime compare_notice_indexes -- --ignored
cargo bench --locked -p millrace --bench funding
cargo bench --locked -p millrace --bench settlement
cargo bench --locked -p millrace --bench storage
cargo bench --locked -p millrace --bench storage -- checkpoints
```

Debug and release each passed 129 tests. All ten opt-in checks passed
in release. The [funding tests](../../crates/millrace/tests/funding.rs)
reverse declaration insertion, restore at every cut with a fresh plan
and a different worker width, and compare the remaining commits.
A separate joint test reorders three two-row blocks and checks each
stable identity against its own expected gap. The suite also covers
disclosure at the offer instant, failed settlement, refusal, abandoned
checks, overflow, mixed postings and changed contractual priority.

### M2 architecture review

The [assessment against AR01–AR09 and P01–P09](../reviews/m2.md) recommends
retaining immutable plans, sparse execution and isolated replay workers.
The [closing review](../reviews/m2-closeout.md) tests those choices against
the original failure cases and identifies what must be checked again in M3.

- [x] **M2.5a. [Accounting](../reviews/m2.md#1-accounting).** Give each
  ledger exclusive ownership of principal and publish it with the same
  checked postings as cash. [Verification](#m25a-verification).
- [x] **M2.5b. [Ordinary throughput](../reviews/m2.md#ordinary-throughput-remains-an-open-correctness-issue).**
  Use validated batch and notice bounds, serve external inbox hits
  directly and skip empty draw work. The [measurements](../benchmarks/throughput.md)
  quantify remaining refusal, retry and standalone queue costs against
  M2.3 and M2.5a. [Verification](#m25b-verification).
- [x] **M2.5c. [Input provenance](../reviews/m2.md#2-input-provenance).**
  Bind each check to its reader and trigger, lower the authorised
  observations and enforce joint publication in live runs and replay.
  Keep explicit external and intervention inputs editable.
  [Verification](#m25c-verification).
- [x] **M2.5d. [Policy and scheduling](../reviews/m2.md#4-policy-changes).**
  Use the checked observations for authored guards. Give validation and
  planning one response-time rule. Retain the immediate successor path
  and test a different guard without changing the scheduler. Explicitly
  reject unsupported timing. Require ordering, conflict, abandonment
  and restore tests for overlapping groups before accepting longer delays.
  [Verification](#m25d-verification).
- [x] **M2.5e. [Explanation](../reviews/m2.md#3-explanation).** Trace
  issuance separately from delivery, using the same stable uses and
  permissions. Distinguish the changed premise, first affected computation
  and observable in the 0.40%, 0.50% and closed-venue fund pairs.
  Verify that privileged evidence stays out of recipient views.
  [Verification](#m25e-verification).
- [x] **M2.5f. [Paired execution cost](../reviews/m2.md#checkpoints-share-bytes-but-repeat-computation).**
  Compare direct decision evidence with full replay. Vary prefix length,
  branch count and divergence position. Check identical, late mismatch
  and changed-opening cases. Quantify retained memory, invalidations,
  allocations and CPU cost. Keep full replay as the reference when
  deciding whether to reuse work. Reassess all findings before M3. [Verification](#m25f-verification).

### M2.5a verification

The [accounting transaction](../../crates/millrace-accounting/src/ledger.rs)
owns the only publication path for cash and loan principal. The
[funding suite](../../crates/millrace/tests/funding.rs) checks the lower-level
API with two ledgers sharing a plan. It abandons an approval, fails after
a partial list, overflows a credit and commits unrelated work after each.
A valid retry posts once. A repeated funded draw fails. The original
standalone loan book is private. The runtime still commits the queues
and any numerical result with the accounting transaction.

Debug and release each passed 131 tests, including the compile-fail
check for the former public book. All ten opt-in release checks from
[M2.4](#m24-verification) passed. The funding example reproduced the
SEK 0, 40 and 0 shortfalls with SEK 40 of final debt in each case.

See the [matched release measurements](../benchmarks/accounting.md) for
construction, execution, retry and recovery costs.

### M2.5b verification

The [phase probe](../../crates/millrace/benches/settlement_phases.rs)
compares absent, dormant and due advances on the same calendar.
The [release controls](../benchmarks/throughput.md) include all outcomes,
notice reads and retries. At one million claims Permuted took
74.91–75.62 ms against 139.75–145.09 in M2.5a. Refused still costs
up to 2.13 ns more per batch than M2.3 in these runs. Recheck the
[P09 decision](../benchmarks/throughput.md#p09-decision) before adding
another event source.

The [settlement tests](../../crates/millrace/tests/settlement.rs) cover
a 257-use batch followed by two more uses, notice timing at equality
and ordered delivery across abandonment when the issued suffix starts
after a gap. The [funding tests](../../crates/millrace/tests/funding.rs)
check that a published draw expires on the next commit. Formatting
and workspace Clippy passed. Debug and release each passed 132 tests.
All ten opt-in release checks passed. The funding example reproduced
shortfalls of SEK 0, 40 and 0 with SEK 40 of final debt in each case.

### M2.5c verification

The [input contract](../design/execution.md#scheduled-checks-in-m25c)
covers one selected check triggered by an external money delivery.
The [provenance suite](../../crates/millrace/tests/provenance.rs) reruns
both host variants from the review. The checker reads SEK 60 before
the simultaneous advance and reports SEK 40 of shortfall. A changed
source with equal cash fails checkpoint compatibility and differs
at the first affected activation. Explicit interventions and external
values survive retry and restore with distinct plan identities.

Formatting and workspace Clippy passed. Debug and release each passed
137 tests. All ten opt-in release checks passed. The settlement and
funding examples reproduced their timing cases. A separate process
resumed the 144-byte C7 checkpoint with a different VM width, zero
shortfall and one policy notice. The [release comparison](../benchmarks/provenance.md)
records the cost of checking the plans together, gathering pre-state
and reconstructing the evidence.

### M2.5d verification

The [policy tests](../../crates/millrace/tests/funding/policy.rs) switch
between positive and negative disclosure and compare a permitted balance
with the delivered offer in both directions. They cover same-batch
observations, unissued notices, unauthorised reads, forged slots,
unsupported delays, the last representable successor and a guard change
before the first delivery. Adjacent offers exercise abort, retry and
restore when a new request replaces one due now. The existing funding
suite checks competing withdrawals and order. The [timing contract](../design/execution.md#advance-guards-and-timing-in-m25d)
keeps overlapping pending groups outside the supported case.

Formatting and workspace Clippy passed. Debug and release passed 143
tests each and all ten opt-in release checks passed. Funding reproduced
SEK 0, 40 and 0 shortfalls. Settlement reproduced its timing cases.
A fresh process resumed the 144-byte C7 checkpoint with exact replay,
zero shortfall and one new notice. The [release comparison](../benchmarks/policy.md)
records the additional eight bytes per shared rule, unchanged worker
allocations and the remaining construction and retry costs.

### M2.5e verification

The [fund comparison](../../crates/millrace/tests/reference/comparison.rs)
identifies the changed lot-size assignment and the first changed
calculation on open paths. At 0.40% the order disappears. At 0.50%
the order remains two shares. The closed venue skips lot pricing and
rounding. A branch switch with equal outputs counts as a changed choice.
The tests include fixed revisions, later edits, unrelated changes,
instance identity and a premise behind an inactive arm.

The [notice pair](../../crates/millrace/tests/funding/notice.rs) first
differs in privileged issuance at commit five and in the policy inbox
at six. A refusal produces no issuance. The [settlement test](../../crates/millrace/tests/settlement/boundary.rs)
removes one of two routes and checks the remaining use stays aligned.

Formatting, workspace Clippy, 150 tests in each of debug and release
and all ten opt-in release checks passed. The lot comparison, settlement
and funding examples reproduced their cases. A second process resumed
the 144-byte C7 checkpoint with exact replay. The [release probes](../benchmarks/explanation.md)
measure the cost of the new checks, including independent plans and a
backlog of 100,000 notices. Full reconstruction remains in place for
the paired execution review in M2.5f.

### M2.5f verification

The [paired probe](../benchmarks/pairs.md) measures one selected decision
and the first different commit separately. For the latter, two live
siblings can start comparison from their [branch point](../design/restore.md#live-branches-in-m25f).
The ordinary full replay path remains available for every comparison.
No on-disk fields changed. At 100,000 prior fund activations, sealing
once cost 1.03–1.32 ms and copying one child cost 1.6 µs. Full recovery
per child cost 62.93–72.70 ms. Copying was slower for an empty history
with 65,536 reserved rows.

[Replay tests](../../crates/millrace/tests/replay.rs) cover changed openings,
unpublished edits, different histories that converge, failure, mixed
commit numbering and nested recovery. [Funding tests](../../crates/millrace/tests/funding.rs)
compare children at every boundary after staging and abandoning work.
Formatting, workspace Clippy, 154 tests each in debug and release and
ten opt-in release checks passed. The lot, settlement and funding
examples reproduced the decisions. A separate process recovered the
144-byte checkpoint, compared siblings and verified its full history
against uninterrupted execution.

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M2.5f live branching and close the M2 architecture review"
cargo test --locked --release --workspace
cargo bench --locked -p millrace --bench pairs
cargo run --locked --release -p millrace --example replay -- save target/m2.mrcp
cargo run --locked --release -p millrace --example replay -- resume target/m2.mrcp
```

## M3. From assumptions to a generated hypothesis

Reuse the M1 expression and M2 experiment history. The first generator takes
a named output and a query such as `submitted_buy_lots >= 1`. Its task is
to derive the conditions under which the query holds. A general search
over economic mechanisms is outside this milestone.

1. **[M3.1 complete](#m31-verification).** Walk backwards through the authored guard, floor, maximum and arithmetic.
   Track units, signs and inclusive boundaries. Return an open obligation
   for an unsupported operation. The expected formula belongs in tests.
2. **M3.2 complete. Assumptions and diagnostic outcomes.**

   - **[M3.2a complete](#m32a-verification).** Represent scoped, typed constraints through shared semantic
     IR. Resolve premises by catalogue ID and revision. Distinguish required
     predicates from candidates under investigation. Define the [four
     diagnostic outcomes](../design/language.md#diagnostic-outcomes) and
     preserve the open predicates already produced by M3.1.
   - **[M3.2b complete](#m32b-verification).** Enforce [required assumptions](../design/assumptions.md#checking-required-assumptions)
     at the earliest justified point. Discharge proven checks, reject
     static violations and retain necessary dynamic checks. A fixed
     two-share lot must fail compilation if one share is required. Testing
     that premise as a candidate must leave the scenario available.
   - **[M3.2c complete](#m32c-and-m32d-verification).** Check consistency and definedness. Explain conflicting
     requirements. Distinguish an empty domain, a counterexample and
     an unresolved obligation. A failed computation proves no claim.
   - **[M3.2d complete](#m32c-and-m32d-verification).** Enumerate the 16 candidate subsets in the
     [assumption example](../design/assumptions.md). Use the derived return
     regions and their boundaries to cover the domain. Recover minimal
     sufficient sets with deletion witnesses. Sampling alone is insufficient.
3. **M3.3 complete. Controlled experiments.**

   - **[M3.3a complete](#m33-verification).** Declare the target, intervention and held-fixed background.
     Reject conflicting experiment instructions. Warn when the intervention
     has no dependency path to the selected observable in the stated scope.
   - **[M3.3b complete](#m33-verification).** Run paired decisions with the same initial conditions while
     changing the lot rule or venue access. Distinguish changed requests,
     lots and shares. Include the changed premise, supporting derivation and
     first downstream difference.
4. **[M3.4 complete](#m34-verification).** Export one versioned, language-neutral result with the query, fixed
   background, observable inputs, prediction, falsifier, support sets,
   counterexamples and authorised references to the graph and trace.
   For a concrete case, report each tested premise by ID and revision
   with its status and permitted evidence. Distinguish a failed candidate
   from an unknown or inapplicable one. Export all four diagnostic outcomes,
   including a rejected selection with no run and a warning alongside a
   successful result. Read the cases from a separate non-Rust process
   without importing private VM details or parsing rendered messages.
5. **[M3.5 complete](#m35-verification). End-of-M3 architecture review.** After all four capabilities are
   integrated, review the complete path from shared semantic IR through
   derivation, consistency checks, paired execution and result export.
   Audit dependency invalidation, provenance, authority, replay and
   search growth. Review all four diagnostic cases for missed errors,
   false alarms, evidence disclosure and the cost of checking valid runs.
   Measure memory, allocation traffic and CPU scaling
   across premise counts and run counts. Rerun the M2 controls, including
   refusal, permuted delivery and retry cases. Reassess the residual M2
   risks in the [M2 reassessment](../reviews/m2-closeout.md). For each
   material design claim, cite its contract, try a counterexample or
   a change to the workload, and state what the evidence
   establishes. Rank remaining risks, compare the cost of alternatives
   and give each proposed correction a verification check. State which
   parts are ready to build on before closing the proof of concept.

**M3 exit.** Pass all [diagnostic acceptance cases](#m3-diagnostic-acceptance-cases).
Under the documented assumptions, recover the open-venue
condition and the first-lot threshold $r_A\ge L_B/480$ for the original
fund with SEK 100,000, weights 0.4 and 0.3 and a B price of SEK 25.
Recover both minimal
supports, `{E,T}` and `{E,R,S}`, and a deletion witness for each member.
Extending the lot domain to three shares must invalidate the old two-premise
guarantee. Changing wealth or price must change the derived threshold without
editing the generator. Report that this is a model-conditional submission
prediction. Any empirical claim needs separate evidence.

### M3 diagnostic acceptance cases

Ship a runnable Rust example and automated tests covering **all four**
outcomes before closing the POC. Start with the working fund, change one
thing at a time and show the diagnostic, what remains valid and the
effect of correcting the setup. Record the command and observed results
here as each case ships. The textual frontend remains future work.

| Outcome | Deliberate change | Acceptance check |
| --- | --- | --- |
| Compile-time error | Under a declared unleveraged mandate, change fixed weights from 80% and 20% to 80% and 50%. | Identify both assignments and the 130% total against the 100% limit. Reject the selection before execution lowering. A total of exactly 100% passes this check. |
| Runtime error | Supply the same invalid weights in one input row after compilation. | Identify the failing instance and values before publication. Leave the last committed batch intact. Verify that a successful retry after correction publishes exactly once. |
| Warning | Change lot size while asking about the desired adjustment before rounding. | Explain why lot size cannot influence this output. Still run the pair and return both adjustments. Selecting submitted lots instead removes this warning even if one particular pair happens to agree. |
| Open obligation | Give the first-lot query a two-step budget, too small to retain both guard arms. | Expose the unsplit predicate and budget limit. Withhold the threshold claim while allowing valid numerical runs. Increase the budget and recover the guarded threshold. |

Weights are constrained by this fund's declared mandate. An experiment
explicitly permitting 130% exposure must pass this particular check.
Also test the fund's positive initial wealth and simple return above
−100% requirements. Keep those predicates in the model. A failed
candidate premise or a falsified prediction is a legitimate research
result. Neither should produce a model error.

### M3.1 verification

[Symbolic analysis](../design/expressions.md#threshold-derivation-in-m31)
starts at the authored lot output. For successful evaluations the
[example](../../crates/millrace/examples/threshold.rs) derives venue access
and the inclusive return threshold $L_B/480$ in 12 steps. Doubling wealth
gives $L_B/960$. The pass contains no fund identifiers or threshold
constants. Fixed background assignments and the original selection stay
attached to the result. Unresolved comparisons remain explicit.

```sh
git log -1 --format=%H --fixed-strings --grep="Implement M3.1 guarded threshold derivation from validated expressions"
cargo run --locked --release -p millrace --example threshold
cargo run --locked --release -p millrace --example threshold -- 20000000 2500
cargo test --locked --release -p millrace --test threshold
cargo bench --locked -p millrace --bench threshold
```

The [integration tests](../../crates/millrace/tests/threshold.rs) cross-check
96 decisions against the VM and exercise sign reversal, zero exposure,
rounding, branch failures, sharing and incomplete derivations. Formatting,
workspace Clippy, 165 tests in each of debug and release and all ten
opt-in release checks passed. The settlement, funding, rebalance and
two-process replay examples retained their expected outcomes. The
[release measurements](../benchmarks/threshold.md) cover validation,
derivation, reuse, allocation and depth up to 100,000 additions.

A complete M3.1 derivation alone establishes neither consistency nor
totality over a proposed domain.

### M3.2a verification

[Typed constraints](../design/assumptions.md#typed-constraints-in-m32a)
can reference inputs and expression definitions beyond the numerical
output. Each use pins a root, premise ID, revision and role. Inspection
distinguishes guard applicability from predicate truth. Execution
validation in M3.2a skipped candidates and fixed-inactive requirements.
M3.2b replaces the provisional rejection of other requirements.

```sh
cargo run --locked --release -p millrace --example constraints
cargo run --locked --release -p millrace --example threshold -- --limited
cargo test --locked --release -p millrace --test constraints --test threshold
cargo bench --locked -p millrace --bench constraints
```

The [candidate example](../../crates/millrace/examples/constraints.rs)
reports `MR-C002` for revision 1 when the catalogue supplies revision 2.
Correcting the query yields an active candidate for output 102.
The numerical plans compare equal.

**Open obligation acceptance case passed.** With a budget of two,
the [threshold example](../../crates/millrace/examples/threshold.rs)
reports `MR-O001` at step zero. It preserves expression 13 ≥ 1 lot,
the budget and `StepLimit`. The VM still submits zero lots for the
`below` fixture row. Retrying with 128 steps recovers the open-venue
condition and the inclusive return threshold $L_B/480$ in 12 steps.
The [tests](../../crates/millrace/tests/threshold.rs) retain the open case
and compare the complete derivations against 96 VM decisions.

The [diagnostic contract](../design/language.md#shared-diagnostic-codes)
defines all four outcomes. The stale reference exercise is separate
from the mandate violation required for M3.2b. The paired warning
is covered in [M3.3](#m33-verification). [Constraint tests](../../crates/millrace/tests/constraints.rs)
cover scope, access, type and revision failures, agreement between
the Rust builder and direct IR construction, sharing and plan isolation.
Formatting, Clippy, 174 tests each in debug and release, and ten
opt-in release checks passed. The fund, settlement, funding and
two-process replay examples passed. The [release measurements](../benchmarks/constraints.md)
cover 1 to 4,096 uses and the unconstrained compiler controls.

### M3.2b verification

**Compile-time and runtime acceptance cases passed.** The
[example](../../crates/millrace/examples/requirements.rs) reports both
assignments and the exact sum of 130% against a 100% limit. Output 101
uses premise 101 at revision 1. Fixed weights produce `MR-C005` before
lowering. Exactly 100% passes and leverage permits 130%. Dynamic weights
produce `MR-R004` for instance 3 in the final block. Batch 1 survives.
Correcting B to 20% publishes batch 2 once.

```sh
cargo run --locked --release -p millrace --example requirements
cargo test --locked --release -p millrace --test constraints --test reference --test bytecode --test provenance
cargo bench --locked -p millrace --bench requirements
```

[Constraint tests](../../crates/millrace/tests/constraints.rs) separate
the two-share rule from a candidate, mandatory static proof, domain
contradiction and guarded arithmetic faults. [Backend tests](../../crates/millrace/tests/reference/requirements.rs)
check wealth and return boundaries, sparse selection, masked division,
error ordering, exact evidence and retry. A failed scheduled requirement
preserves the checkpoint byte for byte. Revising it invalidates restore.
Formatting, Clippy, 185 tests each in debug and release, ten opt-in checks
and two-process replay passed. See the [measurements](../benchmarks/requirements.md).

### M3.2c and M3.2d verification

The [search](../design/assumptions.md#executable-search-in-m32) checks
definedness before inference. Conflicting active bounds identify both
uses with `MR-C007`. Empty subsets have no witnesses. A failed
arithmetic certificate, missing proof step or insufficient budget
returns no classification.

```sh
cargo run --locked --release -p millrace --example supports
cargo test --locked --release -p millrace --test constraints --test threshold --test supports
cargo bench --locked -p millrace --bench supports
```

All 16 masks were classified over 28 exact regions. Minimal supports
were {E,T} and {E,R,S}. With a three-share option 44 regions gave
{E,R,S} and {E,T,S}. The [tests](../../crates/millrace/tests/supports.rs)
verify each single deletion, cross-check every region against the VM,
vary wealth and price and exercise budget refusal. Formatting, Clippy
and 191 release tests passed. See the [search costs](../benchmarks/supports.md).

### M3.3 verification

**Warning acceptance case passed.** The [experiment](../../crates/millrace/examples/experiments.rs)
reports `MR-W001` when the lot intervention targets the adjustment.
Both decisions still return 4,800 öre at 0.4%. The lots target has
no warning and the same verified evidence. The first changed result
is cost per lot. Closing access changes the submission branch instead.
The [tests](../../crates/millrace/tests/experiments.rs) cover stale and
conflicting instructions, background mismatch, out-of-domain decisions,
an unchanged closed-venue pair and equal shares under different lots.

```sh
cargo run --locked --release -p millrace --example experiments
cargo test --locked --release -p millrace --test experiments
cargo bench --locked -p millrace --bench experiments
```

Formatting, Clippy and 193 release tests passed. See the [experiment
costs](../benchmarks/experiments.md).

### M3.4 verification

```sh
cargo run --locked --release -p millrace --example research | python crates/millrace/examples/read_research.py
cargo test --locked --release -p millrace --test experiments
cargo bench --locked -p millrace --bench experiments
```

The independent reader verified six [records](../design/results.md#research-records-in-m34),
all four outcomes, both supports, five deletion witnesses and both
decision traces. It recovered the predictions from the derivation.
The tests deny participant export before writing any bytes and exercise
deterministic encoding and a short sink. Clippy, formatting and 193
release tests passed. See the [costs](../benchmarks/experiments.md#research-export).

### M3.5 verification

**Both POC questions passed for the documented fund.** With access open,
the derived first-lot condition is $r_A \ge L_B/480$. The 28-region
query gives `{E,T}` and `{E,R,S}` with five deletion witnesses. Admitting
three shares yields 44 regions and removes the first guarantee. Doubling
wealth gives $L_B/960$ without changing the generator. These are
conditional predictions of submission. The [review](../reviews/m3.md)
evaluates the design claims, counterexamples and remaining risks.
The [control results](../benchmarks/m3-review.md) include rejection,
correction, proof growth, evidence export and M2 regressions.

| Slice | Implementation |
| --- | --- |
| M3.1 | [Threshold derivation](https://github.com/lejmer/millrace/commit/68312815b4c03fce593144c897353faa783bbd2e) |
| M3.2a | [Scoped constraints](https://github.com/lejmer/millrace/commit/1dc123a62d81ef1d4266febb322fedcd4776ae54) |
| M3.2b | [Static and dynamic enforcement](https://github.com/lejmer/millrace/commit/7854646d648cc3bff17687c26293fc8fdf993221) |
| M3.2c–d | [Consistency and complete support search](https://github.com/lejmer/millrace/commit/ec70fa0a55dd6ea2e33d4429adc91b6ff3353f6b) |
| M3.3a–b | [Controlled decision pairs](https://github.com/lejmer/millrace/commit/6eab6e1f2320d7510ee2cd0ce4c79cfc84ca9202) |
| M3.4 | [Versioned research results](https://github.com/lejmer/millrace/commit/ac8916b71311466edbba549d95535addbb8f286f) |

```sh
git log -1 --format=%H --fixed-strings --grep="Close M3 with the architecture review, provenance regression and VM controls"
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo test --locked --workspace --release
cargo test --locked --release -p millrace --test bytecode --test reference -- --ignored --test-threads=1
cargo test --locked --release -p millrace-runtime compare_notice_indexes -- --ignored
cargo run --locked --release -p millrace --example replay -- save target/m35end.mrcp
cargo run --locked --release -p millrace --example replay -- resume target/m35end.mrcp
cargo run --locked --release -p millrace --example research | python crates/millrace/examples/read_research.py
```

Formatting and Clippy passed. Both debug and release passed 195 tests
each. Ten additional opt-in checks passed in release. The second process
reproduced commits 2 and 3, zero shortfall and one new policy notice.
The reader verified all four diagnostic outcomes, both decision traces,
both supports and all five deletion witnesses. The new [regression](../../crates/millrace/tests/constraints.rs)
failed before retaining the revision of a fixed binding used only in
a proof and passed after the repair. [Experiments](../../crates/millrace/tests/experiments.rs)
also reject changed origins and revisions and withhold the result on
a second-arm failure. No syntax, general solver, parallel replay or
network authority boundary is implied by these checks.

### M3 review follow-up

The [follow-up review](../reviews/m3-followup.md) evaluates each repair
against the original counterexamples. A research session binds one
attempt to its captured result. Minimal support search can stop and
resume without materialising a complete subset table. Frontends can
locate individual diagnostic sites, including both sides of conflicting
bounds. Paired comparisons can borrow reusable storage and retain
selected trials explicitly.

The [measurements](../benchmarks/m3-followup.md) compare the same models
at M3 exit and after the repairs. At 16 candidates the minimal search
visited 111 branches and retained 6,976 bytes. The complete table held
65,536 masks. Warm borrowed comparisons made no heap allocations across
128 pairs. Small decisions needed three fewer setup allocations.
Deadline timing ranges overlapped across revisions.

```sh
git log -1 --format=%H --fixed-strings --grep="Address M3 review findings in research capture, support search, diagnostics and trial reuse"
```

Repeating the [M3.5 checks](#m35-verification) passed formatting,
Clippy, 201 tests in each profile and ten additional release checks.
The independent reader verified six records, all four outcomes, both
traces, two supports and five deletion witnesses. Both paired records
matched the exit revision byte for byte. The aborted record now reports
the failing row's assignments as reduced fractions. Cross-process replay
again reproduced commits 2 and 3, zero shortfall and one new notice.

## Performance evidence through the prototype

Run the [P09 protocol](../design/performance.md) as each workload is introduced.
For new capabilities, establish the first reproducible baseline. Separate
compilation, backend preparation, state initialisation, steady execution
and result export. Record correctness checks alongside timing, allocation
calls and bytes, peak memory, retained capacity and relevant work counters.

| Probe | Vary | Check |
| --- | --- | --- |
| M1 dense decisions | Population from 1,000 through 1,000,000 and kernel width, including a partial final block | One definition and plan. Measure rows per second, bytes per row and scratch per worker. |
| M1 repeated and sparse batches | Repeat at fixed capacity after warm-up, then hold active rows fixed as population grows | Count allocations, row visits and copied bytes. Include selection building and reset. |
| M2 settlement | Total accounts with fixed touched accounts, claims and queue depth | Catch full scans or world copies. Measure latency, queue work, trace growth and restore cost separately. |
| M3 paired experiments | Number of runs and which premises change | Count recompilations, shared plan bytes, invalidations and per-run memory. Report search coverage and cost separately. |
| M3 diagnostics | Proven checks, dynamic checks, early and late failing rows, warning and open cases | Compare matched valid runs. Count retained checks, per-batch work and allocation traffic. Measure failure, retry and diagnostic export separately. |

Do not extrapolate throughput from the 13 correctness cases. Use generated
populations with the same declared economics. If a probe exceeds available
resources, record the limit and the largest completed case. Keep the larger
target unverified.

## After the proof of concept

Continue with the [milestone register](#milestones) and the
[full implementation roadmap](roadmap.md). The [coverage index](roadmap.md#coverage-and-regression-controls)
maps the design axioms and conformance suites to their delivery steps.

### M4 review evidence

[Production mutations](../language/mutations.py) pair each of the 79 syntax
rules with an accepted use and a rejected edit. The parser compares cold
and incremental results in both directions. The review also covers all 20
lexical rules, scope-aware editor navigation, exact external decimals,
declaration-time default validation, closed model constants and dormant
cycles. Selected arithmetic conditions now use the M3 solver, including
joint contradictions and proven facts over defined inputs. Guaranteed
output faults retain their own expression identity. See the [release
controls](../benchmarks/m4-frontend.md#review-controls).
