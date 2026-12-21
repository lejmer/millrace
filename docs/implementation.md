# Millrace implementation plan

**Status** · M1.1 complete. Next is M1.2, extending the expression compiler.

The first proof of concept answers one question. **Can Millrace derive when
a return in asset A triggers an order for asset B, execute the model, then
explain why the order appeared or disappeared under an intervention?**

This is a test of the modelling and reasoning infrastructure. It makes no
claim about fills, price impact or a trading edge.

The [architecture contract](design/architecture.md) and [performance
rules](design/performance.md) apply from the first commit. This plan orders
the work. Follow AR08 for crate ownership from the first implementation.

Apply the [language design checks](design/language.md#review-every-model-feature-now)
throughout M1–M3. Use Rust to build inspectable definitions that a future
textual frontend can also express. Keep syntax design, parsing and source
emission outside these milestones.

## Milestones

| ID | Depends on | Demonstration |
| --- | --- | --- |
| M1 | Existing design | Define a fund in Rust, compile once, evaluate a population through the VM and inspect one decision |
| M2 | M1 | Execute settlement against a deadline, replay from a checkpoint and explain the first divergent event |
| M3 | M1 and M2 | Derive the order threshold from the authored expression and compare paired runs against that prediction |

**The proof of concept ends at M3.** Work directly on `main` through these
milestones. Switch to feature branches and pull requests afterwards. CI
remains a separate later decision. Track completion with a commit reference,
a runnable command and evidence against each exit check. Keep unfinished
capabilities explicit.

## M1. A fund decision from definition to result

### What should run

The following command is the target for the completed M1 workspace.

```sh
cargo run --release -p millrace --example rebalance
```

The example constructs the [cross-asset model](design/expressions.md) with
the [venue access condition](design/assumptions.md). A single activation
evaluates a population of fund decisions. The output identifies each
instance, its signed target adjustment, submitted buy lots, submitted
shares and the rule that allowed or blocked the request. Zero lots means
no submission. A positive quantity is an order request only.

Use the [13 acceptance cases](fixtures/rebalance.csv) as independent inputs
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

### Initial workspace

M1.1 uses six crates under `crates/`. The milestone sets the scope of each
capability. [AR08](design/architecture.md#ar08-rust-workspace-boundaries)
determines where the code lives. Create each subsequent crate with its first
working implementation. Keep the dependency table current as features ship.

| Crate | M1.1 contents | Direct workspace dependencies |
| --- | --- | --- |
| `millrace-core` | Stable IDs, number domains, units and quantities | None |
| `millrace-expressions` | Authored expressions and operand references | `millrace-core` |
| `millrace-model` | Declarations, named results and Rust builder | `millrace-core`, `millrace-expressions` |
| `millrace-plan` | Typed slots, immutable operations and source mappings | `millrace-core` |
| `millrace-compiler` | Binding resolution, type checks, diagnostics and lowering | `millrace-core`, `millrace-expressions`, `millrace-model`, `millrace-plan` |
| `millrace` | Public re-exports, example, integration tests and compile probe | All five above |

Add `millrace-assumptions` for assumption binding in M1.2. In M1.3,
`millrace-backend` owns the kernel contract and `millrace-vm` implements it.
Keep the test adapter in integration tests. In M1.4, `millrace-storage`
owns the population columns and `millrace-runtime` owns activation and commit.
Only assembly chooses a backend. Check the dependencies with
`cargo tree --workspace` as crates appear.

### Build sequence

Each row is a commit-sized objective with a check that can fail before the
next step. Keep the workspace buildable after every change.

| Step | Implement | Demonstrate before continuing |
| --- | --- | --- |
| M1.1 | Create the six-crate workspace above. Provide typed IDs, quantity and unit checks, a Rust builder with named results and a validated plan for one subtraction. | Compile `target_B - current_B` to a typed operation with both source references. Reject SEK minus EUR and an unbound input, naming the offending IDs. No backend dependency. |
| M1.2 | Add the general arithmetic, comparison, branch, lot rounding and output operations used by the full expression. Bind instance columns, assumptions and guards. | Inspect one reusable plan. Check dimensions, invalid lot sizes, access violations and an unsupported operation before execution. Preserve the guard in provenance. |
| M1.3 | Add the AR04 backend boundary, a test-only scalar adapter and the verified vector bytecode VM. | Evaluate the same plan with both adapters. Compare against the fixture, including the exact threshold and its two neighbours. Reject malformed register reads and verify a guarded, inactive division by zero never executes. |
| M1.4 | Add `millrace-runtime`, borrowed batch views, reusable scratch and a single logical batch with staged requests. Assemble the headless example. | Match dense, partial, empty and reordered sparse selections. Force failure in the last block and publish no earlier proposals. Reuse one prepared model for two independent runs. |
| M1.5 | Expose a versioned result projection, source references and an explanation for a selected decision. Add the first release probes. | Trace the SEK 48 adjustment through the one-share, two-share and closed-venue cases. Show the effective assumptions and the branch taken. Record P09 evidence. |

Run `cargo test --workspace` throughout development. By the end of M1,
also run the example in release mode and check the package dependencies.
Keep the fixture assertions separate from the scalar adapter so a shared
compiler error cannot make two backends agree on a wrong answer.

**M1 exit.** The command runs from a fresh checkout. The VM and the
independent adapter pass the same assertions through the same runtime.
Changing a runtime input reuses the plan. Clearing scratch between runs
does not change outputs. Refuse unsupported capabilities explicitly.

### M1.1 verification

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
workspace crates have no external dependencies. Numerical evaluation starts
in M1.3.

Use `Model::new()`, bind the inputs and call `model.define(root, expression)`
for each result. The compiler entry point `compile(&model, root)` checks
the selected result only. Other results may still have unresolved inputs.
This replaces `Model::subtract` and `model.compile()`.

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
with `#[inline]` on `Model::input` and `Model::expression`. The table shows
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

## M2. Transactions, time and replay

Start with the [C7 settlement](design/graph.md) in one currency. Use a
single worker, exact logical times and a fixed topology. Model the ledger,
scheduler, checker and disclosure rule through the same frontend and plan
boundary used in M1.

1. Add an event queue ordered by economic time and batch. Give occurrences
   and deliveries distinct identities. Stage due observations in authorised
   inboxes. Resolve conflicts using declared policy.
2. Commit the buyer debit, fund credit and claim discharge atomically.
   Exercise duplicate delivery, insufficient funds, simultaneous withdrawals
   and a failure after staging. Verify balances, pending claims and queue
   position across retry.
3. Add a manifest, checkpoint at a commit boundary and a trace comparison
   that reports the first divergent event. Restore with a freshly prepared
   backend and an empty workspace. Expose a recipient view and a separate
   privileged trace.
4. Schedule the [funding example](design/execution.md) using its known
   15:58 trigger as a **declared external event**. This isolates delivery,
   priority and replay. Continuous detection of that trigger comes later.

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

## M3. From assumptions to a generated hypothesis

Reuse the M1 expression and M2 experiment history. The first generator takes
a named output and a query such as `submitted_buy_lots >= 1`. Its task is
to derive the conditions under which the query holds. A general search
over economic mechanisms is outside this milestone.

1. Walk backwards through the authored guard, floor, maximum and arithmetic.
   Track units, signs and inclusive boundaries. Return an open obligation
   for an unsupported operation. The expected formula belongs in tests.
2. Resolve premises by catalogue ID. Check consistency and enumerate the
   16 candidate subsets in the [assumption example](design/assumptions.md).
   Use the derived return regions and their boundaries to cover the domain.
   Sampling alone does not establish a proof.
3. Run paired decisions with the same initial conditions while changing
   the lot rule or venue access. Distinguish changed requests, lots and
   shares. Include the changed premise, supporting derivation and first
   downstream difference.
4. Export one versioned, language-neutral result with the query, fixed
   background, observable inputs, prediction, falsifier, support sets,
   counterexamples and authorised references to the graph and trace. Read
   it from a separate non-Rust process without importing private VM details.

**M3 exit.** Under the documented assumptions, recover the open-venue
condition and the first-lot threshold $r_A\ge L_B/480$ for the original
fund with SEK 100,000, weights 0.4 and 0.3 and a B price of SEK 25.
Recover both minimal
supports, `{E,T}` and `{E,R,S}`, and a deletion witness for each member.
Extending the lot domain to three shares must invalidate the old two-premise
guarantee. Changing wealth or price must change the derived threshold without
editing the generator. Report that this is a model-conditional submission
prediction. Any empirical claim needs separate evidence.

## Performance evidence through the prototype

Run the [P09 protocol](design/performance.md) as each workload is introduced.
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

Do not extrapolate throughput from the 13 correctness cases. Use generated
populations with the same declared economics. If a probe exceeds available
resources, record the limit and the largest completed case. Keep the larger
target unverified.

## After the proof of concept

- Build the textual frontend against the existing Model IR. Start with
  the M1.1 subtraction and its diagnostics, then express the fund model
  and verify that a generated program can be read, edited and rerun.
  Use the [frontend acceptance checks](design/language.md#acceptance-checks).
- Replace the scheduled funding trigger with continuous guard detection.
  Compare against the same deadline and replay checks. Add explicit drivers,
  shared shocks, interval refinement and retry tests before stochastic sweeps.
- Add a joint clearing problem and an order-matching example. Track a
  submitted order through fill, settlement and disclosure. Derive prices
  from the chosen mechanism.
- Compare multiple workers with the serial reference. Exercise one compute
  budget across experiments, systems and data. Validate live resolution
  changes and checkpoint migration separately.
- Extend the external projection into a simulation host with control,
  snapshot and change streams. Test client stalls and reconnection before
  building a GUI. Consider native code generation after profiling the VM.

The wider economy, richer stochastic models and open-ended hypothesis search
remain the research goal. Each extension should bring a small scenario with
an independently checkable result.
