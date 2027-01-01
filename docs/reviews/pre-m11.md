# Architecture review before M11

Reviewed the integrated system at `2f61f93d` against [A01–A14](../design/axioms.md),
[AR01–AR09](../design/architecture.md) and [P01–P09](../design/performance.md).
The review covers the production dependency graph, selected implementations
along the public execution paths, workspace regressions and release workloads.
It does not certify every language production or every combination of features.

## Judgment

Keep the split between semantic IR, execution plans, kernels and mutable
runs. It lets us ask whether a premise holds without executing a market,
and replace a numerical implementation without giving it authority to
publish a transfer. The biggest risk was at the boundaries between these
layers. A valid plan could fail in one adapter, while a failed evaluation
could leave apparently valid evidence in another. Freezing those interfaces
would have made both mistakes harder to correct.

Keep one implementation of study execution for Rust, CLI and editor clients.
The owner is now [millrace-studies](../../crates/millrace-studies/src/lib.rs).
A dedicated crate is justified because preparation, case selection and
evidence have one lifecycle and consumers outside the public Rust facade.
The changes below preserve public Rust paths, language syntax and wire
formats. M11 compatibility and release gates are still open.

## Findings and corrections

### High · Legal column aliases failed at the kernel boundary

The checker accepts multiple inputs bound to a column of one type. Both
backends prepare one slot per distinct column. Single activation passed a
view per input, violating the batch contract before numerical evaluation.
Silently choosing the first value would also have hidden contradictory
experiment inputs.

[Preparation](../../crates/millrace-runtime/src/single.rs) now records only
repeated bindings in plan order. Workers validate every required port and
pass the first view once. Conflicts fail before dispatch. Exact integer
widening is valid on rational ports. The regression exercises disagreement,
a missing input and a successful retry on the same VM worker. Batch kernels
and economic evaluation order are unchanged.

### High · Evidence could escape the call or revision that justified it

The procedure VM could solve a system successfully and then fail conversion
of a vector to a scalar cell. Its evidence remained visible through
`solves()`. The [worker](../../crates/millrace-studies/src/selection/computation.rs)
now clears evidence on failed projection. A typed call followed by a failed
scalar call covers this boundary.

The syntax tree rejected stale origins but the workspace fell back to the
original span, allowing a new document to be sliced at old byte offsets.
[Workspace](../../crates/millrace-frontend/src/snapshot.rs) now propagates
the rejection. Host projections and editor locations check the source
revision and UTF-8 boundaries. The test shortens a newer document and
checks the old snapshot remains independently usable.

### Medium · Executable ownership leaked into the public API

The facade owned case iteration, lazy arm preparation, threshold work and
proof retention. The textual frontend therefore imported the entire Rust
API and its unrelated implementations. The study crate now owns these
algorithms and grid discovery. Hypotheses define the outcome vocabulary.
Experiments project committed simulation facts into result batches. Encoders
and publication stay outside the runtime. The facade assembles services
and re-exports their existing interfaces.

The product graph grew from 50 to 51 crates. Counting local normal and build
dependencies including the root, the frontend closure went from 43 to 40.
It gained studies and lost the facade, Rust builder, optimizer and native
backend. The runtime stayed at 14 and compilation at 19. The language
server still reaches the facade via its embedded host, bringing its closure
from 46 to 47. This is a dependency result. No clean-build speedup is
inferred. The [workspace test](../../crates/millrace/tests/architecture.rs)
walks transitive paths and reports an offending chain. It permits test-only
assembly and checks selected ownership rules.

### Medium · Discovery and validation disagreed about observations

A model whose only dynamic feature was an observation from another path
could be suggested as a standalone run. Navigation now shares the dynamic
member predicate with diagnostics. Both inspect direct syntax without
binding a model for discovery. A paired test distinguishes a projected
observation from a plain input observation.

### Medium · Editor overload could prevent cancellation

The embedded host used nonblocking admission while document requests
could block the one reader that receives cancellation. Both now share
[one admission path](../../crates/millrace-lsp/src/server.rs). A full queue
returns a request error and leaves admitted work cancellable. Rejected opens
no longer register phantom documents. Framing limits now cover cumulative
headers and reject duplicate lengths before body allocation. A one-slot
queue test, framing tests and a stdio transcript cover these cases. Edits
and diagnostic publication remain serialized. Large synchronous edits still need separate latency measurements.

### Medium · Case execution repeatedly copied owned data

The baseline cloned every point even for a single visit. Each phase rebuilt
a result tree by extending an empty one. The final probe now takes ownership
of its point. A treatment or another pending probe still gets independent
storage. The first result map moves into the trial and subsequent phases
merge their selected results. Eight outputs now fit inline in the scalar
adapter, trading four additional temporary cell and destination slots for
two fewer heap allocations per wide call. Larger projections still spill.
No change to the case budget, filter order, arithmetic or retained evidence.

## Assessment of the other boundaries

| Area | Judgment and evidence |
| --- | --- |
| Source, syntax, symbols and checking · A01–A02, A08–A09 | Keep immutable revisions, on-demand tokens and separate symbol ownership. A dependency edit must invalidate semantic reuse while unrelated files can retain it. Cold/incremental, name resolution, dimension and contract tests exercise both sides. Localisation stays outside diagnostic identity. |
| Semantic analysis and lowering · A02, A09, A14 | Keep proof scope tied to selected roots and guarded dependencies. Undefined and unreachable cases cannot establish a proof. Tests include inactive division, budgeted expansion, exact lot thresholds and preservation of authored premises on first failure. |
| Optimizer, bytecode, VM and linked kernels · AR03–AR05 | Keep verification independent of emission and require the same failure ordering across widths. Fused floor, competing faults, guarded alternatives and sparse selections have executable controls. Linked code remains a trusted build input. This review makes no portability claim for other targets. |
| Runtime, storage, clocks and stochastic drivers · A03, A05–A07, A12 | Keep one commit authority. Staged clock work, pending deliveries and history must agree after veto or restart. Controls cover shared jump marks, custom memory, same-time batches, notice disclosure, replay and worker isolation. |
| Accounting, markets, networks and scaling · A04, A06, A10–A12 | Keep economic authority separate from scheduling. Revoking an order must preserve prior settlement duties. Tests exercise that distinction, linked mandates, closed stock-flow controls, lost and duplicate replies, checkpoint migration and archive short writes. |
| Research and interventions · A09–A14 | Keep candidate generation separate from validation. Evidence must distinguish changed premises even when decisions match. Sparse and dense support searches agree on tested masks. Holdout checks reject future predictors and overlapping training labels. |
| Host, datasets, CLI, Python and Studio · AR07 | Keep clients on typed committed facts. The host owns permissions and revision identity. Dataset publication writes the completion marker last. Tests cover refusal, replay, independent clients, publication failures, CSV and Parquet selection, slow readers and paged evidence. Human usability still needs participant evidence. |

## Release measurements

Compared the previous merged CLI with the reviewed release on Windows 11
x64 build 26300, Intel family 6 model 198, 24 logical CPUs, Rust 1.100.1
MSVC, Python 3.14. One host at a time, one comparison worker, identical
integer domains and one or eight copies of the input as recorded outputs.
There is no random driver. Both arms use the same revision. Each sample
starts a fresh host and requests a page before timing comparison. The first
pair warms up the system, followed by five pairs with alternating order.
Peak working set includes setup. All 15 comparison responses from the
rebalancing controls matched exactly across builds.

| Cases | Outputs | Baseline median ms (range) | Reviewed median ms (range) | Baseline peak MiB | Reviewed peak MiB |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1,024 | 1 | 2.0 (1.7–2.4) | 2.0 (1.8–2.5) | 10.07 | 10.09 |
| 1,024 | 8 | 3.5 (3.3–4.0) | 3.1 (2.8–3.5) | 11.46 | 11.47 |
| 32,768 | 1 | 60.2 (58.2–67.0) | 54.1 (48.1–67.5) | 64.45 | 64.54 |
| 32,768 | 8 | 97.0 (91.2–119.5) | 78.9 (74.3–92.8) | 64.82 | 64.81 |

The [allocation probe](../../crates/millrace-host/benches/observation.rs)
isolates a comparison after paging. One measured call per configuration
includes both evaluations. At 32,768 cases it recorded the following totals.

| Outputs | Baseline allocations | Reviewed allocations | Baseline allocated bytes | Reviewed allocated bytes |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 328,008 | 196,936 | 113,283,961 | 65,049,529 |
| 8 | 459,476 | 197,332 | 155,276,845 | 73,487,981 |

Allocation traffic fell by two calls per case per evaluation for one output
and four for eight outputs. Total case work remains linear at fixed width.
Peak working set stayed essentially flat because both typed reports still
reside in memory. Keep the change for its lower temporary allocation cost.
These five samples cannot establish a tail latency guarantee or a general
speedup. Clean compiler wall time, compiler peak memory and peak stack
depth were not measured in this comparison.

## Reproduction and limits

Preserve the release CLI built from `2f61f93d` as `target/ar-before.exe`
before building the candidate. Run the allocation probe on both revisions.

```sh
cargo xtask fmt --check
cargo clippy --locked --workspace --all-targets
cargo test --locked --workspace --no-fail-fast
cargo test --locked --release -p millrace --test bytecode --test reference -- --ignored --test-threads=1
cargo test --locked --release -p millrace-runtime --lib -- --ignored --test-threads=1
cargo build --locked --release -p millrace-cli -p millrace-lsp
cargo bench --locked -p millrace-host --bench observation -- --studies
python -B crates/millrace-lsp/tests/editor.py
python -B clients/python/acceptance.py
python -B clients/python/workflows.py
python -B clients/python/studio.py --smoke
python -B docs/benchmarks/ux19.py
python -B docs/benchmarks/ux19_studio.py
python -B docs/benchmarks/ux19_compare.py target/ar-before.exe target/release/millrace.exe
```

655 regular tests passed. All ten opt-in release measurements ran
successfully. Client scripts passed on this machine. Repeat the
[participant tasks](ux19.md#participant-follow-up) before freezing the UI.
The [M11 gates](../contributing/roadmap.md#m11-integrated-release) still require pinned
offline rebuilds, compatibility policy, broader fault and resource testing
and independent reconstruction on a second environment.
