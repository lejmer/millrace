# Millrace

Millrace is a **programming language for economic systems** and a headless
Rust engine for analysing and simulating them. The research question is how
local decisions, contracts and constraints interact across markets to produce
observable behaviour.

Write models in Millrace or construct them through the Rust API.
The text compiler runs exact scalar models, typed functions, native arrays
and static studies. The [language design](docs/design/language.md)
defines one semantic IR and one set of economic rules for every frontend.
The [Edition 1 specification](docs/language/README.md) defines the
[lexical grammar](docs/language/lexical.ebnf), [syntax](docs/language/syntax.ebnf)
and semantic rules. See [types and generics](docs/language/types.md),
[units](docs/language/quantities.md), [native arrays](docs/language/arrays.md)
and [linear systems](docs/language/solve.md). The [language guide](docs/design/syntax.md) walks through
a [complete research program](docs/language/examples/rebalancing.mr).
The [M4 frontend plan](docs/design/frontend.md) introduces immutable
compilation snapshots, on-demand parsing and early editor support.
Build the [language server](docs/design/frontend.md#implemented-interfaces) with
`cargo build --release -p millrace-lsp`. It supports live syntax and semantic diagnostics,
highlighting, document symbols, navigation, completion and indentation. See the
[coverage matrix](docs/design/frontend-coverage.md) for current IR support.

**[Full implementation is underway](docs/implementation.md#milestones).**
The [M4 compiler review](docs/reviews/m4.md) covers the working fund
program, performance evidence and remaining limits. The [M4–M11 roadmap](docs/roadmap.md)
covers the simulation engine, markets, interacting economies, research,
parallel and native execution, external clients and an integrated release.

### Try the text compiler

```sh
cargo build --release -p millrace-cli
target/release/millrace check docs/language/examples/rebalancing.mr
target/release/millrace eval docs/language/examples/algebra.mr estimate --evidence
target/release/millrace eval docs/language/examples/portfolio.mr market_value --lib docs/language/examples/declarations.mr
target/release/millrace run docs/language/examples/algorithms.mr Example
target/release/millrace run docs/language/examples/rebalancing.mr RebalancingFund wealth=10000000 net_flow=0 weight_a=0.4 weight_b=0.3 return_a=1/250 return_b=0 lot_size=1 price_b=2500 venue_open=true
```

The rank-one fit gives `[7/10, 7/10]` with squared residual `1/5`.
The compiler warns about rank loss at the solve operator. The portfolio
is worth 8000 öre. The procedural example returns 12 through a function
argument, a loop and an early return.

`run` accepts JSON arrays for vectors, nested rows for matrices and
`[real,imag]` for complex components. Quote fractional components inside
JSON, for example `'b=["1/3",2]'`. Use `--evidence` with `run` or `eval`
to inspect rank, method and squared residuals. Use `--out NAME` to demand
just one output and its applicable checks.

Run the studies in the same source file with `millrace study FILE NAME`.
For example,

```sh
target/release/millrace study docs/language/examples/rebalancing.mr FirstBuyLot
target/release/millrace study docs/language/examples/rebalancing.mr SufficientConditions
target/release/millrace study docs/language/examples/rebalancing.mr LotSizeEffect
target/release/millrace study docs/language/examples/rebalancing.mr LargerLotsReduceDemand
```

`FirstBuyLot` derives the guarded threshold. Try `--steps 2` to leave the
proof open. `SufficientConditions` reports minimal supports and witnesses
for each removal. `LotSizeEffect` records both arms and warns that the
adjustment has no value path from the intervention. The last study
refutes a strict decrease with a return of `1/200`.

External inputs and results use storage units. The adjustment is 4800
öre (SEK 48), one lot and one share. Use `--out=adjustment_b` to select
one result. `inspect` shows the port types and portable plan. `fmt`
prints a reindented document. `package FILE DESTINATION` writes a new
source bundle exclusively. Use `--lib=FILE` to include other modules.
`verify PACKAGE` checks the container and reruns semantic checks.
`emit FILE NAME --output generated.mr` selects one study, keeps the
module background, checks the generated source and creates a new file.
Omit `--output` to write the program to stdout.
Run `millrace --help` or `millrace run --help` for typed options.
The CLI writes results to stdout and diagnostic excerpts to stderr.
Use `--diagnostic-format json` for one JSON object per diagnostic,
`--locale sv` for Swedish messages or `--color never` for plain text.
See the [implementation log](docs/implementation.md#m4-implementation-log)
for the scope of semantic checking.

[M1–M3 are complete](docs/implementation.md#m35-verification).
The proof of concept derives when a fund submits an order, identifies
minimal sufficient assumptions and tests a controlled intervention.
The [M3 architecture review](docs/reviews/m3.md) evaluates the guarantees
for a trusted research host and the [measurements](docs/benchmarks/m3-review.md)
show how costs grow. Further changes use feature branches and pull requests.

The [fixture](docs/fixtures/rebalance.csv) and [diagnostic cases](docs/implementation.md#m3-diagnostic-acceptance-cases)
exercise the working model and common setup mistakes. The [mandate](#inspect-constraints-and-open-obligations)
and threshold examples cover both errors and the open obligation.
The [paired experiment](#compare-interventions) demonstrates the warning.

The [M3 follow-up](docs/reviews/m3-followup.md) adds resumable search,
source locations, session-bound research export and reusable comparison
buffers. Run the support example to see a paused query resume. The
[measurements](docs/benchmarks/m3-followup.md) compare both search and
evidence paths.

## Repository tasks

Run `cargo xtask fmt` before opening a pull request. Use
`cargo xtask fmt --check` to verify formatting without editing sources.
See [Repository tasks](docs/xtask.md) for the formatting rules and setup.

## Run the fund model

The workspace pins Rust 1.100.1. From the repository root, run

```sh
cargo test --workspace
cargo run --release -p millrace --example rebalance
cargo run --release -p millrace --example subtraction
```

The [fund example](crates/millrace/examples/rebalance/main.rs) compiles
[one model](crates/millrace/examples/rebalance/fund.rs) and evaluates the
13 fund decisions as a single batch in four VM calls. It prints each
signed adjustment in exact öre, submitted lots, shares and venue decision.
A positive quantity is a buy request. The example models no fills.
The [fund mandate](crates/millrace/examples/rebalance/mandate.rs) requires
positive starting wealth, a simple return on A above −100% and a combined
weight of at most 100%. One invalid row rejects the batch.

Pass `-- --input path.csv` after `--example rebalance` to try other
decisions. Use the first nine columns of the [fixture](docs/fixtures/rebalance.csv)
in order, including the header. The example reads unquoted comma-separated
fields, uses `case_id` only as a label and ignores trailing fields.
Add `--bytecode` to the example arguments to inspect the instructions.

The [subtraction example](crates/millrace/examples/subtraction.rs)
runs two instances through the VM and checks the signed adjustments
of SEK 48 and SEK −5.

## Derive the first buy lot

```sh
cargo run --locked --release -p millrace --example threshold
cargo run --locked --release -p millrace --example threshold -- 20000000 2500
```

The [example](crates/millrace/examples/threshold.rs) asks when the fund
submits at least one buy lot. Read the guard and input condition first,
then follow the numbered equivalences back to the authored expressions.
With the original wealth and price, the venue must be open and the return
on A must be at least the lot size divided by 480. The second invocation
doubles wealth at the same price, moving the divisor to 960. Both arguments
use öre.

[Symbolic analysis](docs/design/expressions.md#threshold-derivation-in-m31)
uses the validated model directly. The result is conditional on successful
evaluation. Unresolved steps remain visible.

## Find sufficient assumptions

```sh
cargo run --locked --release -p millrace --example supports
```

The [support search](docs/design/assumptions.md#executable-search-in-m32)
partitions returns from 0% through 1% at the exact order and candidate
boundaries. It checks all 16 subsets. For lots of one or two shares,
access and a return of at least 1/240 suffice. Access, a one-share lot
and a return of at least 1/480 also suffice. Admitting three shares
invalidates the first guarantee. The example prints an order failure
for each single deletion. These are model-conditional submission results.

## Inspect constraints and open obligations

```sh
cargo run --locked --release -p millrace --example constraints
cargo run --locked --release -p millrace --example threshold -- --limited
cargo run --locked --release -p millrace --example requirements
```

The [constraint example](crates/millrace/examples/constraints.rs) asks
about venue access using a stale catalogue revision. Millrace rejects the
query with `MR-C002`. Correcting the reference makes the candidate available
for analysis. Both versions compile to the same numerical plan.

The second command leaves the first-lot comparison open with `MR-O001`.
It runs a valid decision and then increases the analysis budget to recover
the threshold. The [four outcomes](docs/design/language.md#diagnostic-outcomes)
have stable codes.

The [requirements example](crates/millrace/examples/requirements.rs)
fixes the fund weights at 80% and 50%. The compiler reports 130% against
the 100% limit and rejects the selection with `MR-C005`. A 100% portfolio
passes. Allowing leverage also permits the original 130% portfolio.

When those weights arrive in a later row, the VM reports `MR-R004` for
instance 3. Batch 1 remains visible. Correcting B to 20% publishes batch 2.
See the [enforcement rules](docs/design/assumptions.md#enforcement-in-m32b)
and [release measurements](docs/benchmarks/requirements.md).

## Compare interventions

```sh
cargo run --locked --release -p millrace --example experiments
```

Changing the lot rule while targeting the desired adjustment gives
`MR-W001`. Both sides still request SEK 48 before rounding at a 0.4%
return. Selecting submitted lots removes the warning. They fall from
one to zero. At 0.5%, two lots become one and both sides still submit
two shares. Closing access instead changes the submission branch.
See [paired decisions](docs/design/results.md#paired-decisions-in-m33).

## Read research results outside Rust

```sh
cargo run --locked --release -p millrace --example research | python crates/millrace/examples/read_research.py
```

The [reader](crates/millrace/examples/read_research.py) checks six
[research records](docs/design/results.md#research-records-in-m34)
using only the Python standard library. The stream includes a rejected
selection, an aborted activation, an open proof, partial observations
and the same decision pair with two different targets. These records
are for an authorised research host.

## Run the C7 deadline check

```sh
cargo run --locked --release -p millrace --example settlement
```

The [C7 example](crates/millrace/examples/settlement/scenario.rs) starts
with SEK 80 for the buyer and SEK 60 for the fund. Paying C7 moves SEK 50
and discharges the claim in one commit. The fund needs SEK 100 at 16:00.
Settlement in an earlier batch leaves no shortfall. In the check's own
batch or later, the checker still sees SEK 60 and reports a SEK 40 gap.
Only successful settlement issues the policy's 16:02 notice.

The model declares a [scheduled check](docs/design/execution.md#scheduled-checks-in-m25c)
on the contract inbox. The runtime reads the delivered amount and the
fund's pre-batch balance. Calling `commit()?` on a recorded attempt
runs the check when due and publishes it together with settlement.
A failed check leaves cash, debt and the previous result unchanged.
The [provenance measurements](docs/benchmarks/provenance.md) compare
recording, checkpoint size and replay with the earlier host driver.

The [storage review](docs/benchmarks/review.md) compares settlement,
numerical evidence and branch storage costs. The [restore contract](docs/design/restore.md)
describes which state the runtime can reconstruct between logical batches.
The [M2 architecture review](docs/reviews/m2.md) evaluates atomicity,
input provenance, trace coverage and the cost of paired runs. The
[correction plan](docs/implementation.md#m2-architecture-review) tracks
all findings. Each ledger now owns its principal state, so a caller
cannot publish a loan separately from its cash transfer.
The [settlement throughput comparison](docs/benchmarks/throughput.md)
measures ordinary payments, retries and the cost of idle and active facilities.

Declare a single-currency `LedgerIr` with accounts, claims and a request
inbox using `ModelBuilder::declare_ledger`. Compile the ledger and calendar
together. Bind opening cash once per experiment and reuse that binding
for independent runs.

```rust
use millrace::{OpeningBalances, SettlementRun, compile_settlement};

let plan = compile_settlement(model.as_ir())?;
let ledger = model.as_ir().ledger.as_ref().expect("compiled ledger");
let opening = OpeningBalances::bind(&plan, ledger.currency, ledger.openings())?;
let mut run = SettlementRun::new(&opening);
```

To vary cash without recompiling, supply another currency-checked sequence
of `(AccountId, i64)` rows in ascending account ID order to the same plan.
Each account needs exactly one nonnegative amount in minor units.
Each run owns its balances and a compact index of issued notices.
The plan stores delivery order once. Both staged and committed settlement
batches expose `inbox(recipient, inbox)` as an exact-size iterator of
`DeliveryPlan` values. Use `.next()` for the first message or iterate
to read all messages without allocating a collection.

Use `stage_next(through_second)?` to read authorised opening cash and
due messages. Drop the attempt to retry or call `commit()` to publish
the whole batch. For the privileged trace, iterate `batch.outcomes()` on
the committed batch. It yields one `SettlementOutcome` value per request
in decision order, including refusals and duplicates. See the
[posting rules](docs/design/execution.md#atomic-settlement) and
[ledger benchmark](docs/benchmarks/posting-scratch.md).

Use `ModelBuilder` to declare typed inboxes, occurrences and deliveries.
Call `compile_schedule(model.as_ir())` once for a fixed calendar and
`EventQueue::new(&schedule)` for each run. Call `stage_next(through_second)`
to inspect the earliest due batch. Its `inbox(recipient, inbox)` exposes
the messages admitted for that address. Call `commit()` to publish them
or drop the attempt to retry. See the [scheduling rules](docs/design/execution.md#fixed-external-calendar)
and [release measurements](docs/implementation.md#m21-verification).

## Run the funding example

```sh
cargo run --locked --release -p millrace --example funding
```

The [funding model](crates/millrace/examples/funding/facility.rs) declares
a SEK 40 offer at 15:58. The policy requests it on delivery unless C7's
notice has reached the policy. Approval moves cash and creates an equal
loan receivable and debt. The [example](crates/millrace/examples/funding/main.rs)
restarts after request creation and checks the remaining trace against
an uninterrupted run.

| Offer delay | Approval batch | 16:00 check batch | Shortfall |
| --- | --- | ---: | ---: |
| 1 minute | (15:59, 1) | 1 | SEK 0 |
| 2 minutes | (16:00, 1) | 1 | SEK 40 |
| 2 minutes | (16:00, 1) | 2 | SEK 0 |

In the middle case the checker sees SEK 60. The loan posts in the same
batch and leaves SEK 100. C7 settles at 16:01 and the policy receives
its notice at 16:02. See the [execution rules](docs/design/execution.md#scheduled-advances-in-m24)
and [measurements](docs/benchmarks/funding.md).

The [advance policy](docs/design/execution.md#advance-guards-and-timing-in-m25d)
can require a notice, require its absence or compare the delivered
amount and authorised pre-batch balances. The offer recipient is the
reader. Set `response_batches` to one. Other delays fail validation.
The [benchmarks](docs/benchmarks/policy.md) compare both kinds of guard
on identical request streams.

## Resume C7 in a fresh process

```sh
cargo run --locked --release -p millrace --example replay -- save target/c7.mrcp
cargo run --locked --release -p millrace --example replay -- resume target/c7.mrcp
```

The [example](crates/millrace/examples/replay/main.rs) pays C7 at 16:00
in batch 0 and saves before batch 1. The second process prepares the VM
at a different width, checks the fund in batch 1, delivers one notice at
16:02 and compares two live continuations. It also checks the entire
history against an uninterrupted run.

Use `ReplayContext::new(revision, &opening, kernel)?` with a pinned opening
binding, revision IDs and optional numerical binding. Start a `ReplayRun`
with a byte budget for numerical history. Supply only external and
intervention columns for a scheduled check. Record edits to those
columns through the run or its staged attempt. Capture with `checkpoint()`, then save or share the immutable
checkpoint. Use `restore` to continue or `branch` for an independent child.
Supply the same validated inputs on reload. The file refers to the model
and replays its committed prefix, so restore time grows with history.

For several continuations of a live parent, seal once with
`let point = run.branch_point();` and call `point.branch(id, bytes)?`
per child. Each gets private writable state. Keep the point to compare
siblings with `point.first_divergence(&a, &b)?` or save its checkpoint.
Drop it to advance the parent. Children remain usable. For a single
fund decision, compare the two projections directly. See the
[paired measurements](docs/benchmarks/pairs.md) for costs and limits.

Lend `run.settlement().recipient(reader)` to an authorised recipient.
Keep `run.trace()` and `first_divergence` with the privileged host.
A successful payment can issue a notice before anyone receives it.
For an authenticated reader, the host can use `first_inbox_divergence`
to compare delivered messages at one address without revealing pending
messages or the global commit number.
See the [format and limits](docs/design/restore.md#checkpoint-format-v1)
and [release measurements](docs/benchmarks/checkpoints.md).

## Explain a decision

Use a zero-based result position. For the default fixture, try positions
6, 7 and 8. All three aim to buy SEK 48 of B.

```sh
cargo run --locked --release -p millrace --example rebalance -- --explain 6
cargo run --locked --release -p millrace --example rebalance -- --explain 7 --json
cargo run --locked --release -p millrace --example rebalance -- --explain 8
```

| Position | Venue | Shares per lot | Calculation | Submitted shares |
| ---: | --- | ---: | --- | ---: |
| 6 | Open | 1 | SEK 48 / 25 = 1.92 lots, rounded down to 1 | 1 |
| 7 | Closed | 1 | The venue guard selects zero and skips division | 0 |
| 8 | Open | 2 | SEK 48 / 50 = 0.96 lots, rounded down to 0 | 0 |

In Rust, `project_results(&run, RESULT_VERSION)` borrows the latest
commit. Its `outputs()` iterator pairs each typed column with its root
and expression. Call `explain(position)` for the exact intermediate
values, branch taken and input bindings used across all outputs.
The owned decision remains valid after further edits or activations.

Use `decision.write_json(writer)` or the example's `--json` flag to
export one decision. [Result v1](docs/design/results.md) describes the
wire format and how to resolve assumption revisions. The
[release probes](docs/implementation.md#m15-verification) cover up to
one million decisions and measure inspection separately.

## Compare a change in lot size

```sh
cargo run --locked --release -p millrace --example rebalance -- --compare-lot 2
```

The [example](crates/millrace/examples/rebalance/explain.rs) replaces
the original lot-size column with a fixed two-share rule. Each row
compares the same fund and shock across both revisions. For funds
starting with one share per lot, the first changed calculation at an
open venue is the cost per lot, from SEK 25 to SEK 50.

| Return on A | Venue | Desired purchase | Lots | Shares | Order present |
| --- | --- | ---: | --- | --- | --- |
| 0.40% | Open | SEK 48 | 1 → 0 | 1 → 0 | Yes → No |
| 0.50% | Open | SEK 60 | 2 → 1 | 2 → 2 | Yes → Yes |
| 0.40% | Closed | SEK 48 | 0 → 0 | 0 → 0 | No → No |

The closed venue skips pricing and rounding. The [comparison API](docs/design/results.md#comparing-one-premise-in-m25e)
keeps the assigned premise, changed computation and requested outcome
separate. See the [release measurements](docs/benchmarks/explanation.md)
for comparison costs.

## Activate a population

Use [`PreparedModel::prepare(&plan, &backend, target)`](crates/millrace-runtime/src/model.rs)
once. Call `start(instances, columns, capacity)` for each independent run.
Supply unique instance IDs and one [typed column](crates/millrace-storage)
per distinct column ID. Capacity bounds the whole selection. The target
width bounds a single worker call.

Call `run.activate(selection)` with a dense range or sparse row indices.
Read the returned batch by instance position and output root. A failure
leaves `run.latest()` and its sequence unchanged, even in the final block.
Each run retains only the latest committed batch. Between activations,
`input_mut` edits that run's inputs and `reset_worker` rebuilds its scratch.
The committed input snapshot keeps earlier decisions explainable after edits.

## Check numerical execution

The [vectorised VM](crates/millrace-vm) implements the
[backend contract](crates/millrace-backend). Construct
`millrace_vm::BytecodeBackend { instruction_limit: 1024 }`, choose a
maximum block width in `Target`, then call `prepare(&plan, target)`.
Preparation emits and verifies bytecode once. Call `create_worker()`
for each independent set of reusable buffers. The worker's
`evaluate(inputs, outputs)` accepts a dense range or an ordered list
of row indices. A failed call leaves all output slices unchanged.

The VM and a test-only scalar interpreter use the same
[checked arithmetic](crates/millrace-numerics). Both check all 13 fund
cases against the [fixture](docs/fixtures/rebalance.csv).
Run the checks and the release comparison from the workspace root.

```sh
cargo test --locked -p millrace --test reference
cargo test --locked -p millrace-numerics
cargo test --locked --release -p millrace --test reference measure_blocks -- --ignored --nocapture --test-threads=1
cargo test --locked --release -p millrace --test reference measure_activation -- --ignored --nocapture --test-threads=1
cargo bench --locked -p millrace --bench allocations
cargo bench --locked -p millrace --bench deadlines
```

The [numerical specification](docs/design/expressions.md#numerical-semantics)
covers exact integers and ratios today, with floating-point and complex
domains planned. The [VM design](docs/design/architecture.md#ar04-a-replaceable-kernel-backend)
describes typed registers, broadcasting and lazy masked branches.
The [conformance suite](crates/millrace/tests/reference/conformance.rs)
checks exact lot boundaries, instance selection, failure provenance and
retries across eight widths. The scalar adapter stays in the test and
benchmark targets. A separate [allocation probe](crates/millrace/tests/reference/allocations.rs)
counts calls and bytes without instrumenting the timed runs.

## Emit, verify and inspect bytecode

The [emitter](crates/millrace-bytecode-emitter) turns a checked execution
plan into [typed bytecode](crates/millrace-bytecode). Inspect the fund
instructions alongside their expression and root identities.

```sh
cargo run --locked --release -p millrace --example rebalance -- --bytecode
cargo test --locked -p millrace --test bytecode
cargo test --locked --release -p millrace --test bytecode measure_emission -- --ignored --nocapture
cargo test --locked --release -p millrace --test bytecode measure_verification -- --ignored --nocapture
```

Call `millrace_bytecode_emitter::emit_bytecode(&plan, instruction_limit)`
with a budget for one kernel. The limit includes conversions, control
markers and stores. An exhausted budget reports the step and demanding
output. The example uses 1,024 instructions as its limit.

The [fund test](crates/millrace/tests/bytecode/rebalance.rs) compares
all 26 emitted opcodes and source records with a hand-written table.
At 256 lanes, allocating registers by last use reduces the register
payload from 63,512 to 20,504 bytes. The [guard tests](crates/millrace/tests/bytecode/emission.rs)
show why a shared division may need separate instructions on different
paths.

Pass the emitted program to [`millrace_bytecode_verifier::verify_bytecode`](crates/millrace-bytecode-verifier).
The verifier checks types, slots, source records and the writes reaching
each read under nested guards. On success, `VerifiedBytecodeProgram`
provides read-only access to the tables and the maximum branch depth.
The example verifies the program before printing it. See the
[VM measurements](docs/implementation.md#m136-verification) for worker
storage, throughput and current limitations.

## Build and analyse a plan

The [Rust builder](crates/millrace-model) `ModelBuilder` constructs
[`ModelIr`](crates/millrace-model-ir). Use `model.define_expression(id, expression)`
to add an [`ExpressionIr`](crates/millrace-expression-ir) and
`model.declare_output(root, id)` to expose it. Multiple roots can share a
definition. Call `compile_output(model.as_ir(), root)` for one output or
`compile_outputs(model.as_ir(), &roots)` for several.

To inspect the calculation before execution lowering, use the staged API
shown in the [fund example](crates/millrace/examples/rebalance/main.rs).

```rust
let model = fund::build_model()?;
let selection = validate_outputs(model.as_ir(), &fund::OUTPUTS)?;
let facts = analyze_values(&selection);
let cost = facts.get(OperandIr::Expression(fund::COST));
let plan = lower_to_execution_plan(&selection);
```

The resulting `ValidatedModelSelection` covers the requested outputs and
their dependencies. Other definitions may still be incomplete. The
[compiler naming rules](docs/design/architecture.md#compiler-naming-rules)
distinguish semantic IR, analysis results and execution plans.

The fund's lot cost is positive on valid inputs because the price and lot
size must both be positive. The [value analysis](crates/millrace-value-analysis)
records that fact separately from the model. The [type checker](crates/millrace-type-checker)
uses the types defined by [symbols](crates/millrace-symbols).
[Compilation](crates/millrace-compilation) coordinates the passes and
[execution lowering](crates/millrace-lowering) builds the immutable
[plan](crates/millrace-execution-ir).

## Design

Start with the [design axioms](docs/design/axioms.md). They define what a model
must declare, what a run must preserve and how a researcher can trace a result
back to its assumptions.

The [executable graph specification](docs/design/graph.md) defines mechanisms,
typed ports, state changes and information delivery. Its settlement example
shows how event ordering can change a fund's ability to pay.

The [mathematical expression specification](docs/design/expressions.md)
defines how to evaluate and analyse those mechanisms. It derives the return
in one asset that triggers a whole-lot order in another.

The [assumption system](docs/design/assumptions.md) defines how to resolve
model rules, detect contradictions and find minimal sets of premises for a
claim. It uses the same order to distinguish a necessary condition from a
premise used in one derivation.

The [execution semantics](docs/design/execution.md) specify how continuous
processes, discrete events and simultaneous decisions interact. A funding
example shows when a loan arriving at a deadline counts towards payment.

The [architecture contract](docs/design/architecture.md) defines the Rust
implementation boundaries. All frontends share one semantic IR.
The compiler lowers validated selections to portable execution plans.
[Analysis placement](docs/design/architecture.md#choosing-the-representation-for-an-analysis)
depends on the evidence a question needs. The bytecode VM and future
native backend consume the same plan. The runtime owns economic commits.

The [performance and Rust architecture rules](docs/design/performance.md)
are binding from the first prototype. They define how to separate model
analysis from execution, scale to large populations and verify performance
without changing economic outcomes.

The [storage contract](docs/design/storage.md) defines which data runs
share and how to measure private state, temporary work and evidence.
Run `cargo bench --locked -p millrace --bench storage` to reproduce the
[posting and transaction scratch comparison](docs/benchmarks/posting-scratch.md).
The [conditional scheduling comparison](docs/benchmarks/conditional-scheduling.md)
covers the earlier notice index change. The full probe includes one
million claims and peaked at about 730 MB of
process working set. The notice index for one million declarations takes
127,000 bytes per run.

The fund model runs headlessly.
A separate client in any language should be able to explore the graph, replay
events and compare experiments through a versioned interface.
