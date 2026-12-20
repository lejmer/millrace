# Millrace architecture contract

**Binding from the first prototype** · [Design axioms](axioms.md) ·
[Performance rules](performance.md) · [Execution semantics](execution.md)

Millrace is a headless Rust engine for defining, analysing and simulating
economic systems. Its first modelling frontend is a Rust API. Its first
execution backend is a vectorised bytecode virtual machine (VM).

**The model defines the economics. The plan describes the computation.
A backend evaluates batches. The runtime alone commits economic effects.**

The requirements AR01–AR09 govern implementations and reviews. The linked
specifications define observable behaviour and P01–P09 govern cost. A change
that crosses these boundaries must explain why and update the contract
explicitly. Examples illustrate the requirements. Crate names, concrete data
structures and method signatures may evolve within them.

## AR01. One model, three representations

| Representation | Authoritative for | Lifetime |
| --- | --- | --- |
| Model IR | Economic definitions, stable identities, typed relationships, equations, assumptions and sources | Versioned and shared by frontends, compiler and analysis |
| Execution IR | Validated operations, bindings, scheduling constraints, state layout and provenance mapping | Immutable execution plan, reusable across compatible runs and backends |
| Runtime state | Actual populations, relationships, clocks, pending work, observations, balances and driver state | Mutable and private to one run |

IR means intermediate representation. A backend may derive bytecode, native
code or other private artefacts from the plan. These are disposable. No model,
checkpoint or client command may depend on their instruction addresses.

```mermaid
flowchart TD
    F["Rust API or external definition"] --> M["Model IR"]
    M --> A["Symbolic analysis"]
    M --> C["Compiler"]
    C --> P["Execution IR"]
    P --> V["Bytecode VM"]
    P --> N["Future native backend"]
    P --> R["Runtime"]
    V --> K["Prepared kernel interface"]
    N --> K
    K --> R
    R --> S["Run state and commits"]
    S --> T["Trace and snapshots"]
    T --> A
    T --> U["External clients"]
```

The arrows show data and artefacts. Rust dependency direction is specified
in AR08. A run selects a prepared implementation. It does not need both
backends present.

## AR02. A language-independent modelling surface

Rust builders, imported definitions, a future visual editor and generated
hypotheses must express the same [economic graph](graph.md). They produce
typed data with a versioned schema. All frontends pass through the same
validation. There is no separate GUI interpretation of economic rules.

- Define a mechanism, its [expressions](expressions.md) and its port contracts
  once. Instantiate it over a population with per-instance state, parameter
  bindings and relationships. A million households sharing a policy need
  one policy definition.
- Preserve stable definition, instance, port, link, driver and
  [assumption](assumptions.md) references. Preserve source locations and
  distinguish different uses of a shared expression.
- Represent a custom operation by a versioned identifier, typed signature,
  declared dependencies, analytical capabilities and permitted effects.
  Resolve implementations through a registry during preparation. Rust
  closures, object addresses and native function pointers cannot be the
  persisted definition of a model.
- Keep household policies, instruments and institutional rules in model
  definitions or domain libraries. The engine provides general primitives
  for quantities, relationships, time, constraints and atomic updates.

A new combination of supported primitives must be runnable without rebuilding
the engine. A genuinely new primitive may require a new implementation.
A textual language and parser are optional future frontends.

## AR03. Compile economic structure into an immutable plan

The compiler takes a pinned model revision, its structural assumptions and an
execution contract. Its result is a validated plan or diagnostics tied to
model IDs. Compilation must account for the following work.

1. Bind names, declarations, scopes and port endpoints. Check units, economic
   identities, access, effect authority and required model capabilities.
2. Build instantaneous and delayed dependencies. Identify joint problems,
   event triggers, read and write sets, resource conflicts and opportunities
   for independent evaluation. Reject unresolved instantaneous cycles.
3. Choose storage layouts, typed slots, active-set indexes and relationship
   access paths. Record when a layout or index must be rebuilt.
4. Lower expressions into typed operations with explicit operands, guards,
   output destinations and domain checks. Preserve lazy branches, arithmetic
   rules, reduction order and declared failures.
5. Precompute invariant work, share equivalent calculations and group
   compatible instances. Record the premises behind each optimisation and
   map operations and results back to all relevant model uses.

The plan describes **what** a kernel computes and the legal dependencies
between kernels. VM register numbers, byte offsets, CPU features and machine
instructions belong to backend preparation. The compiler may describe
logical temporary lifetimes and data layout requirements. A backend chooses
how to implement them within the execution contract.

### Reuse and invalidation

| Change | Required action |
| --- | --- |
| New seed or initial balances under the same schema | Initialise independent run state and driver bindings |
| Parameter value within the validated domain, read at execution | Rebind the value and recompute affected outputs |
| Parameter used to fold a branch or specialise a kernel | Invalidate dependent deductions, plan fragments and prepared code |
| Add one relationship supported by an existing dynamic index | Update the run's relationship storage and affected dependencies at a commit boundary |
| Change a port type, joint rule or structural dependency | Revalidate affected structure, publish a new plan revision and migrate state if continuing a run |
| Change only the execution backend | Prepare the same compatible plan for the selected backend |

Revalidate any affected binding before reuse. An old plan remains immutable
for other runs. Cache keys must cover semantic dependencies, arithmetic and
replay requirements. Prepared code additionally depends on backend version,
target capabilities and the implementations it calls. A cache miss or eviction
must not change the result.

## AR04. A replaceable kernel backend

The runtime depends on a small backend contract. A backend prepares a
validated plan once, declares its scratch requirements and supplies
batch evaluators. Selection happens outside scalar loops. The following
Rust sketch illustrates ownership and dispatch.

```rust
pub trait Backend {
    fn prepare(
        &self,
        plan: &ExecutionPlan,
        target: &Target,
    ) -> Result<Box<dyn PreparedProgram>, PrepareError>;
}

pub trait PreparedProgram: Send + Sync {
    fn scratch_layout(&self, kernel: KernelId) -> ScratchLayout;

    fn evaluate(
        &self,
        kernel: KernelId,
        inputs: BatchInputs<'_>,
        outputs: BatchOutputs<'_>,
        scratch: &mut Scratch,
    ) -> Result<(), EvalError>;
}
```

The boxed program is allocated at preparation. The runtime can select a
backend at a coarse boundary and issue one call per kernel batch without
boxing individual values or mechanisms. This is an internal Rust interface.
External clients use AR07.

The prepared program owns its executable artefacts. The plan and prepared
program can be shared across simulations. A call receives the following.

| Boundary | Contract |
| --- | --- |
| Kernel ID | Plan-local identity, validated against the prepared program's plan revision |
| Inputs | Borrowed typed views of permitted state, parameters, observations, trial values, supplied innovations and a dense range or sparse selection |
| Outputs | Exclusive, bounded destinations for provisional values, effect proposals and provenance references |
| Scratch | Reusable worker-local storage sized for the selected kernel and maximum batch width |
| Failure | A classified diagnostic mapping the failed operation and affected instance back to model identities |

Inputs remain immutable for the evaluation. The program cannot retain batch
borrows, access an unrestricted world object, draw from a global generator,
advance a clock, enqueue a committed event or mutate a ledger. Proposals
remain invisible until the runtime validates the entire economic batch.
On failure, discard all provisional writes from the failed attempt. Handle
insufficient capacity explicitly without truncating effects or duplicating
them on retry.

Preparation must reject unsupported operations, layouts, numerical modes or
replay requirements before execution. An explicitly configured fallback may
select another compatible backend and must be recorded in the manifest.
A silent change in precision or behaviour is forbidden.

### First backend — vectorised bytecode

Lower a kernel into verified instructions over typed registers. A register
can represent a scalar, a broadcast value, a mask or a bounded vector of
lanes. Dispatch an instruction over the active lanes of a batch. Verify
operand types, initialisation, register and buffer bounds, allowed operations
and control flow before execution. Check dynamic bounds at execution.

For example, the desired purchase of B in the [rebalancing model](expressions.md)
can use the following plan and VM lowering when the recorded assumptions
justify the simplified equation and arithmetic order.

| Execution IR operation | Illustrative VM instruction |
| --- | --- |
| Multiply wealth by target weight A | `mul r0, wealth, weight_a` |
| Multiply that amount by target weight B | `mul r0, r0, weight_b` |
| Multiply by the return of A | `mul r0, r0, return_a` |
| Stage the signed target adjustment | `store adjustment_b, r0` |

Each instruction covers a block of funds. A partial final block, an empty
selection and non-contiguous active rows must all work. An inactive lane
cannot issue an effect, consume a draw or trigger a domain failure from a
branch that the model did not take.

Use liveness to reuse temporary storage. Permit operation fusion only when
it preserves the declared arithmetic, guard semantics, diagnostics and
provenance. For a dense block use contiguous slices. For a sparse block
pass a compact selection or gather the selected rows into reusable scratch.
The output mapping must preserve instance identity under either strategy.
A vector instruction need not be a hardware SIMD instruction.
Measure throughput and intermediate memory traffic before selecting widths
or adding specialised kernels.

### Future native backend

A native implementation lowers the same typed operations directly. It
provides the same preparation, evaluation, scratch and failure semantics.
It may use a JIT or ahead-of-time compilation. The choice of code generator
is open. The VM must remain available as a reference and portable backend.

A backend change must leave model definitions, scheduling, economic state
ownership, client schemas and checkpoint meaning intact. Rebuild private
artefacts on restore. Check replay compatibility before resuming on a
different backend. Exact replay requires agreement on rounding, overflow,
reduction order, contraction of floating-point operations and branch
outcomes. Report incompatible targets explicitly.

Compare the logical outputs of the two evaluators for the same inputs.
The ordering of private temporaries and the bytes in scratch can differ.
The selected proposals, their provenance, active-lane errors and permitted
numerical differences are governed by the plan. A native implementation
that publishes a fill or samples a driver directly bypasses the runtime.

**Replacement test.** A second backend must be addable through its adapter,
registration and build configuration. Requiring edits to the model language,
the economic scheduler or every mechanism to recognise that backend violates
this boundary.

## AR05. Bulk storage and specialised representations

Use the representation suited to the operation. The mathematical graph
defines relationships. Executing a model must not require chasing a heap
object for each node, link or expression.

| Workload | Starting representation | Constraint |
| --- | --- | --- |
| Economic definitions | Typed directed multigraph with port and boundary bindings | Preserve original endpoints when collapsing subsystems |
| Equations | Interned expression DAG with distinct use sites | Preserve independently variable bindings and guarded dependencies |
| Compiled dependencies | Dense typed IDs and compact adjacency ranges, such as CSR | Keep mutable relationships out of immutable adjacency unless explicitly specialised |
| Population state | Typed columns or measured blocks of frequently co-accessed fields | Share definitions and store per-instance values in bulk |
| Economic relationships | Indexed tables of endpoints and attributes | Support forward and reverse access where required |
| Assumptions | Revisioned catalogue and reverse dependency index | Identify affected results and specialisations |
| Execution provenance | Append-only committed records or reconstructible history | Retain model identities across plan revisions |

For example, aggregate household debt by scanning its column. When one
employer defaults, use the employment index to visit affected households.
Maintain employer-to-employee access when the model needs that traversal.
Include index construction, updates and memory in the cost estimate.

Stable IDs cross checkpoints, traces and client boundaries. Resolve them
to compact typed slots for execution. Detect stale references when a slot
is recycled. Compaction must update or invalidate affected mappings without
changing economic identity or priority.

### Ownership within a simulation

```rust
pub struct PreparedModel {
    plan: ExecutionPlan,
    program: Box<dyn PreparedProgram>,
}

pub struct Simulation {
    model: std::sync::Arc<PreparedModel>,
    state: SimulationState,
    workspace: Workspace,
}
```

`SimulationState` contains everything needed to continue the run, including
the current logical instant, populations, dynamic topology, indexes or their
reconstruction inputs, pending events, observation histories, random driver
state and required solver history. `Workspace` holds reusable buffers for
active selections, provisional updates, reductions and solver trials.

A value needed to resume a run belongs in state or must be reproducible from
the checkpoint and manifest. Clearing scratch between committed batches must
leave the next result unchanged. Reserve and reuse storage in bulk. Bound
memory across concurrent runs and workers, including queues and retained
capacity. Shared ownership of a prepared model does not extend to an
individual reference count per agent.

## AR06. Scheduling, effects and parallelism

The [runtime](execution.md) owns economic time, continuous advancement,
guard detection, random driver identity, observations, activation, arbitration,
validation, commitment and replay. It invokes prepared kernels for pure
calculations, including residual evaluation during a joint solve. It can
delegate numerical methods to specialised libraries while retaining control
over which trajectory prefix or solution becomes authoritative.

A **logical batch** groups actions at one economic instant with a common
pre-state. A **kernel batch** groups work for computation. A logical batch
can span many kernel calls. Finishing a vector block grants no permission
to publish it early.

For example, two withdrawals of SEK 70 and SEK 50 may occupy different
blocks and each see the same SEK 100 balance. The runtime must collect the
proposals and apply the declared priority once. When the SEK 70 request
ranks first under the all-or-nothing rule, SEK 30 remains regardless of
which block finished first.

| Parallelism | Unit of work | Isolation requirement |
| --- | --- | --- |
| Experiment | Independent run or replicate | Private state and explicit coupling of shared exogenous drivers |
| System | Independent tasks in the active dependency graph | Compatible read and write sets, guards and timing |
| Data | Ranges or selections within a kernel | Disjoint provisional destinations or a declared reduction |

Use one compute budget across all three levels. A nested kernel must not
silently start a new full worker pool. Isolate asynchronous I/O from CPU
scheduling. Bound temporary storage per worker and use deterministic merge
rules where order matters. Assign driver identities by economic occurrence,
including across retries, never by worker or vector lane.

## AR07. Headless operation and external clients

The engine must support in-process Rust use and a separate simulation host.
A GUI, Python research client or experiment coordinator can use the host
without linking Rust code. The CLI may embed the engine or call the host.
Both routes must use the same validated operations and economic rules.

- **Commands** identify the model, run and intended operation. Include an
  effective instant for interventions. Validate permissions and record
  commands that affect outcomes. Pause and checkpoint at consistent boundaries.
- **Inspection** exposes versioned definitions, assumptions, diagrams,
  derivations and trace references through permitted projections. A client
  can resolve an output to the original equation after optimisation.
- **Bulk data** uses typed, batched transfers for population columns and
  results. **Live updates** identify their snapshot and predecessor in the
  authorised view. A viewer can detect gaps and resynchronise.
- **Isolation** keeps formatting, rendering and transport outside kernels.
  Bound per-client queues independently of mandatory audit storage.
  Disconnecting a viewer cannot change the run.

Define schema versions, compatibility and unsupported-feature diagnostics
independently of Rust object layout. JSON or Protocol Buffers for control,
Arrow IPC for bulk data and Parquet for historical results are candidates.
No encoding or transport is mandated by this contract.

## AR08. Rust workspace boundaries

Each component below owns its implementation from the first milestone
that uses it. Create its crate under `crates/` with the first working code.
Leave future crates absent. Temporary consolidation across these boundaries
is prohibited. If ownership needs to change, revise this contract and the
[implementation plan](../implementation.md) together.

| Crate | Responsibility |
| --- | --- |
| `millrace-core` | Typed identities, dimensions, quantities, clocks and shared diagnostics |
| `millrace-expressions` | Typed expression definitions, operators and use sites |
| `millrace-assumptions` | Catalogue, scope resolution and effective bindings |
| `millrace-model` | Graph, model definitions and Rust builders |
| `millrace-analysis` | Symbolic transformations, proof obligations, interventions and hypothesis analysis |
| `millrace-plan` | Backend-independent Execution IR, validation contracts, layouts and model mappings |
| `millrace-compiler` | Binding, dependency analysis, optimisation and lowering into plans |
| `millrace-backend` | Preparation and kernel contracts, typed batch views and scratch requirements |
| `millrace-vm` | Verified vector bytecode, register allocation and execution |
| `millrace-storage` | Columns, relationship indexes, slots, active sets and update buffers |
| `millrace-numerics` | Numerical methods, solver kernels and convergence diagnostics |
| `millrace-stochastic` | Driver realisations, coupling, refinement and stochastic integration |
| `millrace-runtime` | Clock, scheduler, solver coordination, atomic commits, replay and checkpoints |
| `millrace-accounting` | Ledger definitions, posting rules and reconciliation checks |
| `millrace-experiments` | Run construction, parameter sweeps, paired experiments and comparison |
| `millrace-protocol` | Versioned language-neutral command, observation and result schemas |
| `millrace` | Public Rust API and assembly of compatible implementations |
| `millrace-cli` | Command-line operations through the same public contracts |

The following dependency rules apply to the workspace.

- Keep `millrace` focused on re-exports, assembly, examples and integration
  tests. Inner crates never depend on it. Put the model builder in
  `millrace-model` and the compiler entry point in `millrace-compiler`.
  The model and plan must each build independently of the compiler and
  of each other.
- Keep common IDs and value types below the components that use them. Put
  cross-references between expressions and assumptions behind typed IDs.
  Resolve them in model validation. Avoid cyclic crate dependencies.
- The compiler consumes the model and produces the plan. Analysis may
  supply justified transformations. The runtime can execute a prepared
  plan without a compiler or symbolic analyser in its evaluation loop.
- The runtime and VM both depend on the backend contract. The contract
  depends on plan types and narrow borrowed views. Neither the runtime
  nor the plan depends on a concrete VM, native code generator or GUI.
- Storage supplies the views. Backend implementations cannot reach through
  them to the complete simulation state. Domain libraries contribute
  definitions, kernels and validators through general extension points.
- The public assembly layer selects implementations. A host adapts the
  public API to protocol messages. The protocol exposes no private memory
  layout, and the engine's inner layers do not depend on transport code.

## AR09. Acceptance criteria

Use the following checks as the relevant capabilities become executable.
Apply [P09](performance.md) to performance-sensitive changes. These are
requirements for the implementation, not measured results.

| Change or test | Required evidence |
| --- | --- |
| Add a frontend | Equivalent model definitions produce equivalent validated bindings, equations and dependency mappings |
| Prepare a backend | Reject incompatible plans and unsupported modes before execution, with stable source references |
| Replace the VM | Run identical plan inputs through a second implementation using the same runtime and compare outputs, effects and diagnostics |
| Change vector width | Exercise empty, single, partial, dense and sparse selections. Inactive division by zero remains unevaluated. |
| Optimise the order calculation | Reproduce the [lot thresholds](expressions.md), including exact boundaries, and recover the original assumptions |
| Change a specialised assumption | Invalidate dependent artefacts. A compatible runtime-only parameter change reuses the plan. |
| Reorder workers or split a batch | Recover the same withdrawal decision and meet the declared replay guarantee |
| Resume a run | Recreate scratch and backend artefacts, then recover the pending loan request exactly once in the [funding example](execution.md) |
| Grow the population | Measure sparse visits, dense throughput, allocations, capacity and peak memory using the [performance probes](performance.md) |
| Attach, stall or disconnect a GUI | Preserve economic outcomes, observation permissions and required trace coverage |

For the first prototype, demonstrate the backend boundary with a small
independent reference evaluator or test adapter. Compare its results against
hand-calculated examples as well as the VM. Before adopting a native backend,
run the same conformance cases under each supported numerical mode. Check
the first divergent operation and economic commit on failure. Report cold
preparation cost separately from repeated execution.

The first implementation can be small. Its essential path is a Rust model
definition, a validated plan, a prepared bytecode program, a headless run
and an inspectable result. Additional frontends, native code generation,
distributed coordination and a graphical client can follow independently.
