# Execution choices and replay

[Exit checks](../implementation.md#m9-implementation-log) · [Measurements](../benchmarks/m9.md) · [Review](../reviews/m9.md)

## Choose a plan

Start with the exact scalar `ExecutionPlan` returned by `compile_outputs`.
Keep the source selection and original plan alive for explanations.
`optimization::passes::optimize(&plan, Through::Share, entries)` is
optional. Budget one entry per input, step, output and requirement.
If the sum exceeds the limit, use the original. No rewrite expands the
graph. The pass reads in definition order, then marks live steps in
reverse order and compacts once. It checks signatures before and after,
reconstructs the schedule and remaps every dynamic requirement operand.

| Through | Last enabled transformation |
| --- | --- |
| Fold | Track successful checked constants. Materialise exact zero or one where the type admits the corresponding plan literal. Keep a failed operation at its original demand site. |
| Specialize | When a guard is fixed, forward the selected result step. Fixed inputs retain their original revisions. |
| Fuse | Forward a result through type-preserving neutral arithmetic. Keep the evaluation of both operands whenever either discarded operand could fail. |
| Share | Intern equal typed operations with identical ordered operands. Include the authored identity in the key when the operation itself can still fail. |

A live output must designate a step. Aliases to raw inputs stay as
operations. Constant propagation can prove more than the literal set
can represent. A neutral term never justifies deleting a failing operand
of `x - x`. Input columns stay in their original order and all selected
domains are checked, including unused columns. A live branch retains
lazy arm evaluation. The VM fuses adjacent verified vector division and
floor with the same destination and source register into one lane walk.
It retains the ratio for other consumers. A failure still points to
the division. There is no floating-point reassociation.

Use `Revision::destination` to follow an old step to its new slot.
A dead step has no destination. `origins` recovers the ordered list
of contributors. Follow old operands, output IDs, requirements and
input revisions through `original()` to explain a folded guard.
`uniform` identifies proved constant results. The bytecode emitter
selects scalar broadcasts or vectors from physical operands, then
reuses dead registers. `Cache` retains one optimisation result for one
pass level. Equal selected plans can share an entry. A change to a fixed
binding, assumption revision, guard, output order, requirement or check
invalidates a hit. Reuse prepared programs explicitly through their
borrowed model. No process-wide cache retains a study.

Procedure loops are a separate execution IR. After structural
verification, a unique frame definition depending only on immutable
parameters, literals, ports or other proved invariants can be initialized
on its first actual demand inside the loop. This also covers a small
allowlist of pure operations. Skip later evaluations in that frame.
Empty loops and bypassed branches cannot introduce a failure. Calls,
solves, evidence, iteration variables and multiply written destinations
stay in place. Calls and iterations retain their logical work charges.

## Choose a backend

The portable VM stays the default. The [scaling example](../../crates/millrace/examples/scaling.rs)
checks the same CSV rows using the VM and linked native kernels.

```sh
cargo run --locked --release -p millrace --example scaling
cargo run --locked --release -p millrace --example aot
```

For another scalar plan, use `millrace::native::generate(&plan)` during
the build. Write the returned Rust source into its own module in a
consumer with a dependency named `millrace`. Pass `&module::BACKEND`
to `PreparedModel::prepare`. The [generator example](../../crates/millrace/examples/aot.rs)
emits the three modules used by the [fixtures](../../crates/millrace/examples/rebalance/kernels.rs).
Refresh them together and run `cargo xtask fmt` after a generator change.

The adapter emits checked Rust integer and rational operations and
Boolean branches in demand order. It only shares definitions visible
in the current scope. It limits the sum of input, step, output,
requirement and emitted definition counts to 16,384, with demand depth
at most 96. A deeper or larger plan can use the VM. Native preparation
checks the layout, physical capacity, binding authority, types and
the fingerprint of the generated body before returning a program.
A compatible body can bind new values because the frame reads the
current plan's constants, requirement metadata and source identities.
The digest detects mistakes in pairing code and plans. Generated
code must be compiled and linked by a trusted build.

The compiler selects the host ABI and instruction set at build time.
M9 has no dynamic loader or executable memory allocator. The target
contract is exact scalar arithmetic. Procedure images, continuous
solvers and economic commits stay with their existing owners. Checkpoints
refer to the economic plan and bindings. Restore can change the worker
width and backend on a compatible target. Rewriting the graph changes
the plan, so retain the original revision for an existing checkpoint.

## Partition work

Create one `parallel::Compute` for the CPU budget. Use `evaluate` for
a slice of independent experiments or system jobs. Each closure owns
one mutable slot. For a dependent system, first resolve the input cut
and allocate separate proposals. After the join, consume them in the
model's order, including for checked sums and conflict resolution.
Never perform independent commits to the same ledger from a closure.

Use `run.parallel(&pool, extra_bytes)` to reserve a team. Keep it
across calls. The extra budget covers kernel scratch payloads and
the auxiliary column view arrays. The serial worker, pool, task stacks,
allocation headers, backend handles and simulation storage are separate.
The team chooses at most one worker per available block and at most
the pool size. Insufficient space for two workers selects the serial path.
Multiple live teams share CPU capacity. Divide the scratch budget among
them at construction. A nested call to the same pool never creates
a second pool.

The runtime partitions only selected positions into contiguous groups
of kernel blocks. Repeated sparse rows are legal. Each partition owns
disjoint slices of the inactive buffer. Reverse order changes which
subtree is offered first. After both sides finish, a lower selection
position wins over a higher one, including failures from different
blocks. The runtime captures inputs and swaps the buffer once on success.
Failed calls preserve the last publication. Scheduled checks still
require their authorised trigger.

## Distribute independent systems and replicates

```sh
cargo run --locked --release -p millrace --example distributed
```

The [example](../../crates/millrace/examples/distributed.rs) exchanges
binary requests and responses with separate worker processes over pipes.
The [recovery test](../../crates/millrace/tests/network/distributed.rs)
uses a completed trade in one system to determine a topology edit in
another. Each worker already has the compiled plan. Only compatible,
trusted workers and checkpoint storage are supported. These messages
grant access to all partition state. They are unsuitable for viewers.

1. Supply an ordered list of plans and realisations to
   `partitions::Coordinator::new`. Plans must share the start tick and
   the study must use a common clock. Keep all parties to an atomic
   transaction or a same-instant feedback cycle in one partition.
2. Declare a `Dependency` for each required exchange. Its tick is the
   last instant to finish before using the producer's output. `begin`
   cannot cross the earliest barrier. A newly discovered earlier
   dependency cancels speculation beyond it. An influence at or before
   a published tick is a late-input error. Recover an earlier cut before
   changing committed history.
3. Derive the next boundary edits from `exchanges()` and `read` on
   committed state. Dispatch one request per slot. The worker restores
   the snapshot, applies any network edits, advances with its own
   compatible kernels and returns a provisional checkpoint. Cancellation
   is polled at transition boundaries. Only built-in driver laws are
   supported by this adapter.
4. Retry a lost request with identical edits. A new attempt supersedes
   the old one. Messages bind the request bytes, including epoch, attempt,
   committed image, partition, edits and horizon. Check the receipt.
   Duplicate and stale replies never publish. A worker failure leaves
   the whole cut unchanged. The caller owns retry timing and transport.
5. Call `publish(safe_through)` only when the external dependency owner
   knows that no unreported input can affect the interval. All partitions
   must have finished the same horizon. Persist the coordinator checkpoint
   before exposing durable effects. On restart an unfinished round is
   discarded. Recompute from the saved cut with the same boundary inputs.

The caller supplies limits for partitions, dependencies, attempts per
slot per round, transition count, message bytes and total bytes per cut.
Both committed and provisional cuts may be live. Include concurrent worker
state, message buffers, decoder storage and the durable checkpoint
separately. Bound outstanding transport requests at the sender. A
checksum detects corruption. Authentication and disclosure control
belong to the host. This protocol ensures one publication per successful
round inside the engine. External side effects require their own
transactional sink.
