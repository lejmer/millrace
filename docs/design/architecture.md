# Millrace architecture contract

**Binding from the first prototype** · [Design axioms](axioms.md) ·
[Performance rules](performance.md) · [Execution semantics](execution.md)

Millrace is a model-oriented scientific programming language designed for
[experimental safety](experimental-safety.md). Its headless Rust engine
uses the same semantic IR for the Rust API and the textual frontend.
The default backend is a vectorised bytecode virtual machine (VM).
A linked Rust backend can run supported numerical kernels.

**The model defines the system under study. The plan describes the computation.
A backend evaluates batches. The runtime alone commits effects.**

The requirements AR01–AR09 govern implementations and reviews. The linked
specifications define observable behaviour and P01–P09 govern cost. A change
that crosses these boundaries must explain why and update the contract
explicitly. Examples illustrate the requirements. Crate names, concrete data
structures and method signatures may evolve within them.

## AR01. Semantic IR, execution IR and runtime state

Millrace has one language. Its **semantic intermediate representation (IR)**
combines Model IR, Expression IR and Assumption IR. These are parts of
one canonical program representation. A model references expressions
and premises by identity.

Distinguish three independent design decisions.

- **Domain.** What the program describes, including economic structure,
  mathematical definitions, algorithms, premises, scenarios and studies.
- **Stage.** What has been resolved and which guarantees hold. Authored
  semantic IR can contain errors. Only validated selections reach execution
  lowering. A prepared kernel additionally satisfies a target contract.
- **Ownership.** Which component can change a representation or perform a
  pass. Use [AR08](#ar08-rust-workspace-boundaries) to enforce dependency
  direction and independent consumption. A new keyword alone justifies
  neither a new IR stage nor a new crate.

| Representation | Authoritative for | Lifetime |
| --- | --- | --- |
| Model IR | Economic definitions, inputs, relationships and result uses | Shared model revision |
| Expression IR | Pure expressions, operand identities and guarded alternatives | Shared model revision |
| Assumption IR | Named premises, scope, revisions, evidence and admissible variation | Shared model revision |
| Additional semantic domains | Modules, functions and contracts, mechanism interfaces, scenarios, interventions and research requests | Pinned program and dependency revisions |
| Analysis results | Resolved bindings, inferred types, control flow, value facts and proofs | Selected roots and the premises and revisions each result depends on |
| Execution IR | Typed operations, slots, outputs, scheduling constraints and source mappings | Immutable plan shared across compatible runs and backends |
| Plan analysis (partly implemented) | Facts about selected operations under specified bindings, guards and execution guarantees | Particular plan revision and supporting assumptions |
| Backend artefacts | Verified instructions, physical layouts or native kernels | Prepared target and backend version |
| Runtime state | Populations, relationships, clocks, pending work, observations, balances and driver state | Private to one run |

Symbols represent declared and structural types. An inferred type lives
in a separate analysis table keyed by expression identity. A backend may
derive bytecode or native code from the plan. No model, checkpoint or
client command may depend on instruction addresses.

```mermaid
flowchart TD
    F["Rust builders"] --> S["Semantic IR"]
    T["Text and binding"] --> S
    G["Visual editor"] --> S
    H["Generated models"] --> S
    S --> A["Analysis tables"]
    S --> V["Validated selection"]
    A --> V
    A --> Q["Research queries"]
    V --> L["Execution lowering"]
    L --> P["Execution IR"]
    P --> D["Plan analysis"]
    D --> U["Justified transformations"]
    U -->|New validated revision| P
    D --> C["Check candidate findings against semantic IR"]
    S --> C
    C --> Q
    P --> B["Bytecode backend"]
    P --> N["Native backend"]
    B --> K["Prepared kernels"]
    N --> K
    K --> R["Runtime"]
    P --> R
    R --> X["Traces"]
    X --> Q
```

This diagram shows information flow, including future components. AR08
defines crate boundaries. The [implementation plan](../contributing/implementation.md)
records the subset that runs today. Arrows represent data dependencies.
Research and optimisation are optional. The runtime can execute a prepared
plan with no active compiler or symbolic analyser.

### One program, different computational structures

The full language adds declarations to the shared semantic representation.
Keep the program's dependency revisions, exports and instantiations
independently addressable. Scenario bindings refer to instances. Study
declarations refer to selections, intervention sets and evidence requests.
Their run history, search frontier and results belong to a particular
investigation. Never write those results into a shared model.

Mathematical definitions describe a dependency graph. A block-bodied
`func` also needs ordered control flow, local storage and return paths.
Give both function forms a common signature, contract and call identity.
Represent procedural bodies with explicit blocks, branches and loops.
Keep a call inspectable even when specialised or expanded. A loop back
edge is legal within an algorithm. An instantaneous cycle between model
definitions still needs declared joint solution semantics. An economic
feedback loop across instants belongs to the scheduler. These distinctions
survive lowering. Local mutation confers no authority to commit an effect.

## AR02. One language, many frontends

**A textual programming language is a required long-term capability.**
The [language design](language.md) applies from the first Rust implementation.
Rust builders, textual programs, imported definitions, a visual editor and
generated hypotheses must express the same [economic graph](graph.md) in
semantic IR. All frontends use the same semantic checks, analysis and compiler.
The textual frontend may diagnose syntax and resolve names, but a model
built directly through the Rust API must face the same economic validation.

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
Programs composed from existing primitives must be expressible as readable
source, including programs generated by analysis. Preserve their meaning
when emitting text and reading it back. The proof of concept establishes
the semantics through Rust before work begins on syntax and parsing.

## AR03. Compile economic structure into an immutable plan

### Two lowering stages

1. **Semantic lowering** constructs semantic IR during binding. For text,
   collect declarations and imports before resolving uses in a declarative
   scope. Respect statement order for procedural locals. Emit symbols,
   typed references, definition and use IDs, and revisioned source mappings
   directly. Preserve unresolved references and deferred obligations for
   diagnostics and analysis. Keep syntax, error recovery and editor lookup
   tables frontend-local. Rust builders and generators enter at the same
   semantic boundary without constructing syntax.
2. **Execution lowering** accepts only a validated selection of that IR.
   It assigns dense slots and maps each operation and output back to the
   authored definitions and uses. It must preserve branch laziness,
   numerical domains, failure conditions and access restrictions.

This revises the earlier plan for a separate, persistent bound tree.
Binding and semantic construction are distinct responsibilities and can
share a traversal. Add another whole-program representation only if a
concrete recovery, tooling or incremental workload demonstrates a need.
Measure the extra traversal, allocations and retained bytes against the
direct path. Never make a syntax-derived tree a prerequisite for shared
semantic checks.

### Semantic validation

Establish model validity on shared semantic IR before execution lowering.
Resolve references, scopes, permissions and
assumption revisions. Check operator signatures, dimensions and economic
identities. Build instantaneous and delayed dependencies. Reject unresolved
instantaneous cycles and identify joint problems, event triggers, read and
write sets and effect authority. A guarded calculation must be valid in its
declared domain. Retain any required execution checks on the guarded path.

Apply the [assumption error rules](assumptions.md#checking-required-assumptions)
here, before execution lowering. A statically established violation of
a required assumption rejects the affected selection. All frontends
share that decision and map the diagnostic to their own source uses.

The [four diagnostic outcomes](language.md#diagnostic-outcomes) must
survive the boundaries between validation, analysis, execution and
inspection. Successful validation can carry warnings. Analysis can
return a partial derivation with open predicates. Keep those facts
available to the caller without requiring a failed execution. A
rejected selection must be diagnosable without a plan or run ID.
Pass compact identities and typed evidence across these boundaries.
Format messages outside the numerical loop.

**Representations and transformations have separate ownership.** IR crates
own data, structural invariants, identities and inspection. Passes own
inference, semantic validation, proofs, optimisation and translation.
Analysis borrows an immutable snapshot. Keep its facts in separate tables
and preserve each deduction's premises, guards and source references.
An analysis can return unknown. A required safety obligation must be
discharged, preserved as a permitted dynamic check or rejected.

[A15 experimental safety](experimental-safety.md) applies from the
original use to the published claim. Preserve information dependencies,
experimental roles, scoped trust, numerical guarantees and evidence
through both lowering stages. Every removed check needs a justification
under the selected revisions. The runtime can enforce the residual checks
without rebuilding the semantic graph. A client cannot upgrade an outcome
or remove the conditions attached to it.

For example, the positive domains of price and shares per lot establish a
positive product on successful evaluation. The result depends on both
input declarations. A fact confined to an open venue cannot justify
unconditional evaluation. See [value analysis](expressions.md#compile-time-facts).

### Choosing the representation for an analysis

Use the most lowered representation that preserves the facts needed for
the question and its explanation. Prefer a higher level if lowering would
erase the distinctions that matter. Analyse at more than one stage when
each stage exposes a different question. A proof required to admit a
selection cannot depend on executing that selection.

| Question | Authoritative input | Typical work |
| --- | --- | --- |
| Is this economic use legal and what follows from its premises? | Semantic IR, selection and catalogue | Units, permissions even in dormant branches, consistency, contracts, symbolic thresholds and sufficient assumptions |
| What can this particular computation depend on or safely omit? | Execution IR plus its guards, bindings and numerical contract | Intervention reachability, cancellation, range and overflow analysis, liveness, safe sharing, loop invariants and independent lanes |
| How should this target execute it? | Backend representation and target | Instruction selection, physical registers, mask layout, vector width, target scheduling and native optimisation |
| Which path actually ran and what became visible? | Committed history, authorised inputs and replay | Realised dependencies, draw identities, first divergence and disclosures |

Two current examples fix the distinction. [Threshold derivation](../../crates/millrace-symbolic-analysis/src/derive.rs)
needs the validated economic selection. [Experiment validation](../../crates/millrace-experiments/src/design.rs)
walks plan operands, including guards, to distinguish a missing path from
an exactly cancelled one. A requirement can reject an activation without
computing the observed value. A path through `x - x` can cancel on every
successful run while evaluating `x` can still fail.

### Optimisation, provenance and research feedback

1. Analyse a pinned plan. Index facts by the revision, selected outputs,
   applicable premises and guards, specialised bindings, numerical mode
   and replay contract. Record what each fact depends on. Distinguish a
   guaranteed fact from a conjecture or an observed execution.
2. A pass proposes a transformation with explicit preconditions. Preserve
   active paths, authority, checked arithmetic, error identity and order,
   rounding, dependence on draws, provisional outputs and required evidence.
   If equivalence is unresolved, retain the original operation. A warning
   about cancellation alone never authorises deletion.
3. Check rewritten plan invariants before publishing an immutable revision.
   Reuse unaffected tables, invalidate dependent facts and prepared code,
   and bound repeated passes by work and storage budgets. On budget
   exhaustion retain a valid plan. Never mutate a plan used by a live run.
4. Preserve many-to-many origins through folding, fusion, inlining and
   splitting. Keep a compact mapping from a plan operation and result use
   through transformation records to definition IDs, premise revisions,
   guards and authored uses. A removed operation may still matter to an
   explanation. Resolve spans and text outside the kernel. Honour the
   reader's permissions when following a trace.
5. A plan finding may suggest a semantic result. Submit the proposed
   claim with its scope and supporting evidence to independent semantic
   validation against the original selection. Record a proved conditional
   result, a counterexample or an open question. Never promote a specialised
   fact to a universal premise or use a rewrite as its own justification.

For example, the reference fund suggests `adjustment_b = 12_000 * return_a`
in SEK under fixed wealth, weights, zero return on B and zero external
flow. Recover all those premises before claiming the relationship. Change
wealth and the coefficient must be derived again. Even a valid algebraic
identity may change where bounded arithmetic overflows. Proof of the
relationship and permission to replace the executable operations are
separate decisions.

### Plan construction

The compiler takes a pinned revision, structural premises and an execution
contract. After validation, choose layouts, active sets and relationship
indexes. Record invalidation conditions. Precompute invariants and share
equivalent operations only when their premises and uses remain recoverable.
The runtime retains responsibility for validating and committing effects.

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

### Threshold analysis in M3.1

The [symbolic pass](../../crates/millrace-symbolic-analysis/src/derive.rs)
borrows a `ValidatedModelSelection` before execution lowering. It shares
the value analysis rules for binding domains. A derivation holds the query,
its background and a reference to the original selection, keeping units,
authored uses, guards and assumption revisions inspectable. Local indices
link steps within a single query. Neither the VM nor the execution plan
owns this analysis.

[Conditional equivalences](expressions.md#threshold-derivation-in-m31)
describe successful evaluations. Discharging the predicates of a
particular scenario, proving consistency and establishing coverage are
separate obligations. No threshold is used to suppress an execution
check or change the model.

### Constraint analysis in M3.2a

[Constraint analysis](assumptions.md#typed-constraints-in-m32a) extends
one output graph with the operands of selected premises. `TypedConstraintSelection`
borrows definitions from the model. It exposes the resolved uses and their
typed dependencies for inspection. It cannot be passed to execution
lowering. Only `ValidatedModelSelection` carries that guarantee.

The dependency pass traverses the output definitions first and then
the guard and predicate operands. A direct input can identify a
constraint as its first use without inventing a source expression.
The type checker runs the same binding, access, column and operator
checks over the extended graph. Execution validation consults only
required uses. A candidate cannot add a numerical column, change
the plan or supply a proof. See the [costs](../benchmarks/constraints.md).

### Requirement enforcement in M3.2b

The [assumption solver](assumptions.md#enforcement-in-m32b) consumes
the checked graph and resolved inputs. It uses the pure evaluator's
checked arithmetic. Only deferred predicates introduce evaluation
steps. A static decision can remove dependencies, so validation rebuilds
the smaller graph in that case. The execution plan records every
required use in output order. Uses of the same deferred declaration
and revision on the same row share the first check. The plan comparison
and replay manifest include these decisions and their revisions.
Retain the identity and revision of named fixed inputs used only to
prove a predicate or resolve its guard. Folding the comparison must
preserve the dependencies needed to distinguish those plans.

The emitter schedules checks before output stores. Guards use the
ordinary mask stack. The verifier checks the demand order, guard scope,
requirement index and typed operands against the plan. The VM preserves
selection order across faults and evaluates the predicate only on active
lanes. The scalar evaluator follows the same demand order for replay.
No solver runs in the activation loop. See the [costs](../benchmarks/requirements.md).

## AR04. A replaceable kernel backend

**Execution IR is the last portable representation of the middle end.**
The kernel backend begins at `Backend::prepare`. It consumes an immutable
`ExecutionPlan` and a target, produces a shareable prepared program, and
provides workers with private scratch. Evaluation accepts borrowed views
and returns provisional values or a located failure. Calendar, settlement
and other runtime plans remain with the scheduler. The backend never
receives authority over the whole simulation.

| Ownership | Responsibilities |
| --- | --- |
| Middle end | Semantic validation, execution lowering, portable plan analysis, required checks and target-independent optimisation |
| Bytecode backend | Emission, verification, register assignment, masks and VM evaluation |
| Native backend | Translation to a target IR, target optimisation, machine code and loading or linking a callable kernel |
| Economic runtime | Activation, clock, information, draws, arbitration, validation, atomic publication, rollback and replay |

For an LLVM implementation, LLVM IR and the JIT or object generation and
linking pipeline would all be private to the native backend. Neither LLVM
nor a particular packaging strategy is required. A target may reject an
unsupported contract during preparation. It cannot weaken that contract.

[The backend contract](../../crates/millrace-backend/src/kernel.rs) prepares
one kernel per immutable plan in M1.3.1. The target sets a nonzero maximum
lane count. The prepared program may borrow the plan. Each worker borrows
its program and owns all its scratch, so a caller cannot accidentally pair
a program with another revision's buffers.

```rust
pub trait Backend {
    fn prepare<'p>(
        &self,
        plan: &'p ExecutionPlan,
        target: Target,
    ) -> Result<Box<dyn PreparedProgram + 'p>, PrepareError>;
}

pub trait PreparedProgram: Send + Sync {
    fn scratch_layout(&self) -> ScratchLayout;
    fn create_worker(&self) -> Box<dyn KernelWorker + '_>;
}

pub trait KernelWorker: Send {
    fn evaluate(
        &mut self,
        inputs: BatchInputs<'_>,
        outputs: BatchOutputs<'_, '_>,
    ) -> Result<(), EvalError>;
}
```

Preparation resolves the distinct input columns in first-use order and
checks fixed bindings. A batch supplies one immutable typed slice per
column, a parallel slice of stable instance IDs and a dense range or sparse
list of row indices. Integer columns may supply rational quantities exactly.
Every selected instance must satisfy its declared input domains even if a
guard skips an operation. Unselected rows need no domain scan.

Output slices follow plan root order. Lane *i* writes position *i* of
each slice and identifies the instance at the selected source row. An
empty selection writes nothing. Check capacity, IDs, physical types and
dynamic bounds. An arithmetic failure identifies the instance, demanding
root, failing source expression and reason. Follow the source expression
to its operands and assumptions. Both backends stage the entire call
before copying results. The runtime still owns atomicity across calls.

The [reference adapter](../../crates/millrace/tests/reference/adapter.rs)
is confined to tests and benchmarks. It starts at the roots in order and
evaluates operands left to right with a bounded explicit stack. Cache a
shared result once per instance. Evaluate the guard before demanding
either arm. Keep fixture assertions and the arbitrary-precision arithmetic
oracle independent of this evaluator.

The boxed program is allocated at preparation. The runtime can select a
backend at a coarse boundary and issue one call per kernel batch without
boxing individual values or mechanisms. This is an internal Rust interface.
External clients use AR07.

The prepared program owns its executable artefacts. The plan and prepared
program can be shared across simulations. A call receives the following.

| Boundary | Contract |
| --- | --- |
| Kernel identity | The worker identifies the single prepared kernel in M1. A multi-kernel plan will require plan-local kernel IDs. |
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

**M1.3.2 defines the in-memory format.** The
[bytecode crate](../../crates/millrace-bytecode) has no dependency on
the compiler, runtime or backend implementations. The scalar test
adapter continues to interpret the execution plan directly.

A `BytecodeProgram` borrows the exact plan that defines its steps and
outputs. It owns a register count for each bank and shape, three typed
constant pools, a flat instruction array and a separate source array.
These tables are private backend artefacts. Checkpoints retain model
identities independently of their layout.

| Representation | Meaning |
| --- | --- |
| `BytecodeRegister<T>` | Physical index in the scalar or vector bank for `i64`, `Rational` or `bool`. A vector of Booleans uses one packed mask, rounded up to whole 64-bit words. |
| `BytecodeOperand<T>` | A typed register, constant pool index or dense column slot. A constant is scalar. A column is a vector. Scalar reads broadcast under the active mask. |
| `BytecodeColumnSlot` | Index in the distinct batch columns in first-use order. Fixed bindings use the pool for their declared domain. |
| `BytecodeOutputSlot` | Index in plan output order. Each store targets a provisional destination. |
| `BytecodeSource` | The plan step and output demanding that instruction. Follow the step to the expression, operands, guard and input premises. Follow the output to the root identity. |

The [instruction set](../../crates/millrace-bytecode/src/instruction.rs)
specialises integer and rational arithmetic, maxima and comparisons.
Use `IntegerToRational` for the integer side of a mixed product and for
each integer operand of division. `FloorRational` writes an integer.
An integer floor uses a copy. Copy and store instructions cover all three
domains. An opcode determines the types of its operands and destination.
Column compatibility and the legality of scalar and vector combinations
still require verification. Use address-sized physical indices, check
bank size arithmetic before allocation and verify every reference against
the actual plan. Procedure bytecode stores a single opcode per step.
The verifier checks it against the immutable plan, which supplies the
operands and branch destinations without a second, narrower encoding.

A `BeginIf` saves the parent mask and selects the true lanes. `Else`
switches to the complementary subset of the parent. `EndIf` restores
the parent. The markers nest
without arbitrary jumps. A varying branch can merge scalar arms by
copying them into the same vector under complementary masks. A scalar
slot alone cannot hold different results for different lanes.

`BytecodeProgram::from_parts` requires one source record per instruction
and checks its step and output indices. These checks guarantee that
diagnostics can look up the referenced definitions. The array can still
contain invalid instructions or a misleading source association. Only
the verifier can certify a program for execution.

#### Guarded emission and register allocation

M1.3.3 implements [emission](../../crates/millrace-bytecode-emitter)
for plans produced by execution lowering. The emitter trusts semantic
unit checking and checks physical signatures when selecting instructions.
The plan remains immutable. The backend-independent IR has no dependency
on bytecode.

1. Resolve columns in first-use order, sharing a slot for repeated column
   identities. Intern fixed values and literals by domain and canonical
   value. The original bindings and assumptions remain in the plan.
2. Visit roots in order using an explicit work stack. Evaluate binary
   operands left to right. Schedule the guard first, then open a scope
   for each arm. Values already available on entry remain available
   inside. Roll back each arm's new definitions before leaving it.
3. Give every scheduled result a fresh identity. Both arm copies write
   one result. It needs a vector if the guard or either arm varies.
   Finish the shape decision before physical allocation. Scalar values
   inside a varying branch remain local to the active lanes.
4. Record the last read of each scheduled value, including stores.
   Scan forward and allocate from a free list for each domain and shape.
   Reserve the destination before releasing dying inputs. This avoids
   relying on in-place operation support. A repeated operand releases
   its slot once. The result of a branch stays live across both writes.
5. Produce typed instructions and the parallel source map. The demanding
   root is the one that first required that particular evaluation. Every
   output has its own store even when it reuses another root's value.

For example, suppose one output needs a quotient only under guard A
and another only under guard B. It is unsafe to evaluate the quotient
before both guards or to assume A produced it for every lane in B.
The emitter schedules it in each demanding arm. If a preceding output
already demanded it unconditionally, both arms can read that value.
No global guard union or speculation is required.

Separate arm schedules can expand exponentially on shared graphs.
The caller supplies an instruction limit, independent of lane width.
Every emitted operation counts, including conversions and control
markers. On exhaustion return `BytecodeEmissionError::InstructionLimit`
with the attempted source and discard the unfinished program. Never
truncate the calculation or hoist an operation to fit the budget.

#### Verification and execution

M1.3.4 implements [verification](../../crates/millrace-bytecode-verifier)
independently of the emitter. `verify_bytecode` consumes a raw program
and checks it against its semantically typed plan. M1 accepts the
left-to-right demand order above. Register numbering and constant pool
order can differ. The verifier checks each opcode, binding, conversion,
slot, shape, step and demanding output. It requires exactly one store
per output in plan order, outside all branches. In-place writes are
unsupported. New schedules will need corresponding verification rules.

The verifier uses structured scopes to prove lane coverage at any block
width. A definition covers its scope and descendants while its slot
still has that writer. A write to a recycled slot invalidates the old
proof. A sibling cannot read a local definition from the preceding arm.
Both arms must write their result to the same slot, by a copy or by
computing the final arm value directly there. At `EndIf` these writes
cover complementary masks. Only the merged result becomes visible in
the parent. A varying guard or arm requires a vector destination.

The VM must accept only a `VerifiedBytecodeProgram`. The wrapper owns
the original immutable tables and records the maximum nesting depth
for worker preparation. Actual column lengths, scratch sizes at the
chosen width and arithmetic failures remain runtime checks.

M1.3.5 implements the [vectorised VM](../../crates/millrace-vm).
`BytecodeBackend::prepare` runs emission with the caller's instruction
budget, verifies the result, calculates checked buffer sizes and records
jump targets for empty arms. A budget failure reports the attempted
expression and root. The program shares immutable tables across workers.

The worker validates the views, gathers selected inputs into typed banks
and widens integer columns bound to rational inputs exactly. It checks
each distinct column once in plan order. Aliases have identical types.
The single-activation adapter requires a value per selected input ID.
It checks each domain, accepts equal integer and rational representations
for rational ports, and rejects conflicting values for one column before
dispatch. The prepared activation shares the sparse alias list across workers.
The same representation serves dense ranges and sparse lists. Copying
dense columns adds traffic but keeps selection and domain checks outside
the instruction loops. Separate slots stage all outputs. Success copies
the selected prefix to the destinations.

The first error follows selection order, then input or root and operand
order within the instance. A bad row or input restricts execution to
the preceding valid prefix. If an arithmetic instruction fails at lane
$i$, remember its source and continue only on lanes before $i$. An earlier
lane can still fail in another arm or a later root. Every mask is clipped
to the shrinking prefix, including after a join. Even when a later
instruction supersedes the first observed error, no lane is replayed.
A failed call discards the staged results. The next call resets the mask
stack and relies on verified writes for register reuse.

The following rules apply to execution and future optimisations.

- Specialise instructions by [numerical domain](expressions.md#numerical-semantics)
  and operand shape. Dispatch once per instruction per block. Run a
  statically specialised loop for each combination. A single kernel can
  mix domains. Keep tagged binding values out of the VM's inner loops.
- Reuse an input as a destination in a future optimisation only if
  the instruction supports that alias and the old value is dead on all
  affected paths.
- Store integer and rational vectors contiguously in separate worker
  banks. Pack masks into words. Read constants and scalar registers
  directly. Broadcast by reading a scalar across active lanes without
  filling a temporary vector. Evaluate a scalar inside a guarded region
  only when at least one lane demands it.
- Use structured branches. Split parent mask $M$ by guard $C$
  into $M \land C$ and $M \land \neg C$. Save the parent and derive the
  false subset by removing the true subset. Each arm writes only its lanes
  of the result. Restore $M$ at the join. Skip empty masks, use dense
  loops for full masks and iterate set bits for partial masks. Mask out
  unused tail bits. An eager computation followed by a select can expose
  failures from an untaken arm.
- Combine demand across guards in a future optimisation only when the
  guards can be evaluated first without introducing a cycle, changing
  diagnostic order or expanding the expression's domain.

For block width $B$ and peak live vector counts $I$, $Q$ and $M$ in the
integer, rational and mask banks, the initial payload estimate in bytes
is $8BI + 16BQ + 8M \lceil B/64 \rceil$. Account separately for scalars,
temporaries, staging and alignment. Compare widths 64, 128, 256, 512
and 1024 before selecting a default. Hardware SIMD and fusion remain
later optimisations.

Before execution, verify operand types, initialisation, register and buffer
bounds, allowed operations and control flow. Check dynamic bounds at
execution. A broadcast reads a scalar source and requires no separate
vector storage.

The [hand-written fund table](../../crates/millrace/tests/bytecode/rebalance.rs)
retains the original arithmetic order. Its first store stages the signed
adjustment for all active instances. Inside the open arm, promote the lot
size to a rational, multiply by price, divide the clamped purchase by
that cost and floor the result. The closed arm supplies zero lots. After
the join, store the selected lots and multiply them by the original integer
lot size to obtain submitted shares. The guard, both arm copies and the
join all point to the branch step. A separate [nested example](../../crates/millrace/tests/bytecode/guards.rs)
shows two output uses of the same expression.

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

### Linked native backend

A native implementation lowers the same typed operations directly. It
provides the same preparation, evaluation, scratch and failure semantics.
[M9](scaling.md) uses ahead-of-time Rust generation for exact scalar
plans. The VM remains the default. The native adapter checks its linked
body and the live plan before creating any workers.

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

The [storage and computational cost contracts](storage.md) define how
to account for configuration, shared plans, live runs, workers and
evidence. Apply them when reviewing layouts or changing ownership.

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

A [prepared model](../../crates/millrace-runtime/src/model.rs) borrows
an immutable execution plan and owns the backend's prepared program.
Each `Simulation` borrows the program and owns its population, worker,
provisional results and latest committed batch. The program outlives
its workers. Runs can share preparation without sharing mutable state.

At startup, storage checks instance uniqueness, binds columns by ID and
checks lengths and representations. Several inputs can use one column.
A run can edit values between activations while the row identities and
column shapes stay fixed. Storage lends immutable inputs for the whole
activation and mutable provisional destinations for just one block.
Rebuilding worker scratch leaves the population and committed data intact.

As the runtime grows, run state must also cover the logical instant,
dynamic topology, indexes or their reconstruction inputs, pending events,
observation histories, random drivers and required solver history.
Selections, reductions and solver trials can use reusable scratch.

A value needed to resume a run belongs in state or must be reproducible from
the checkpoint and manifest. Clearing scratch between committed batches must
leave the next result unchanged. Reserve and reuse storage in bulk. Bound
memory across concurrent runs and workers, including queues and retained
capacity. Shared ownership of a prepared model does not extend to an
individual reference count per agent.

The [restore contract](restore.md) assigns ownership across these
boundaries. Checkpoint stable identities and committed data or their
pinned reconstruction inputs. Keep disposable plan slots, physical
indexes, unpublished buffers and worker scratch out of durable state.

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

A shared compute pool can cap additional team scratch across concurrent
runs. Admission and the number of tasks may affect throughput only.
Keep order-sensitive failures in logical position order. A coordinator
may transfer a checkpoint by reference only when a worker has the exact
base. Validate the reconstructed image before staging it. A durable
host must confirm storage of the entire next cut before exposing it.
See the [execution guide](scaling.md) for admission, retry and publication.

### Fund activation in M1

The [runtime](../../crates/millrace-runtime/src/activation.rs) accepts
one ordered selection up to the run's logical capacity. It partitions
the selection at the prepared worker's width and evaluates successive
blocks against one snapshot. Repeated positions give repeated results.
The committed batch carries the corresponding instance IDs and a typed
column per output root.

After the final block succeeds, publication gathers selected instance
IDs and input values into one evidence snapshot, switches the result
buffer index and advances the sequence once. An empty selection commits an empty batch with no
kernel calls. On failure the previous batch remains readable, or there
is no batch if the run has never succeeded. Invalid row positions refer
to the whole selection. Only the committed prefix is visible to callers.
This is the publication rule for independent decisions. Settlement can
hold the successful evaluation until the joint commit described below.

### Scheduled observations in M2.1

The Rust builder and any other frontend can populate the same
[`ScheduleIr`](../../crates/millrace-model-ir/src/schedule.rs) on `ModelIr`.
The schedule and numerical roots are separate selections of that model.
`compile_schedule` validates the whole calendar. A numerical compilation
alone makes no guarantee about event declarations.

The [type checker](../../crates/millrace-type-checker/src/schedule.rs)
resolves each occurrence and inbox, checks access, time, type and
multiplicity, then certifies a deterministic order. Execution lowering
takes only a `ValidatedSchedule`. Its immutable `SchedulePlan` contains
the ordered deliveries and an index for each recipient's inbox history.
The low-level plan constructor checks structural consistency and assumes
the same trusted validation boundary as the numerical plan constructor.

The [runtime queue](../../crates/millrace-runtime/src/queue.rs) borrows
the plan. Each run owns a cursor and its latest commit. Only the runtime
advances that cursor. The [fixed external calendar](execution.md#fixed-external-calendar)
can stage a whole batch by borrowing a contiguous slice. The finite
calendar gives a termination bound and requires no mutable heap of future
events.

### Atomic settlement in M2.2

The [ledger declarations](../../crates/millrace-model-ir/src/ledger.rs)
belong to the semantic model. `compile_settlement` selects the ledger and
calendar together. The [type checker](../../crates/millrace-type-checker/src/ledger.rs)
resolves references, permissions and explicit resource priorities.
[Lowering](../../crates/millrace-lowering/src/ledger.rs) maps accounts and
claims to dense slots while retaining their IDs and each request's use site.
The immutable plan checks that requests correspond to calendar deliveries
in the required posting order. Its low-level constructor assumes validated
source permissions and notice routes.

M2.2.1b keeps the opening amounts in a separate
[experiment binding](../../crates/millrace-accounting/src/opening.rs).
The semantic model supplies validated defaults. The binding checks the
ledger currency, exact account sequence and nonnegative amounts before
lending the plan to a run. Rebinding cash preserves the calendar and
topology. Changing routing, currency or priority requires a new plan.
[Compact tables](storage.md#settlement-layout-in-m221b) preserve public
IDs and use checked slots only within a single plan revision.

[Accounting](../../crates/millrace-accounting/src/ledger.rs) stages signed
postings, reconciles the touched accounts and lends a checked write set
to the [runtime](../../crates/millrace-runtime/src/settlement.rs).
The shared plan bounds simultaneous requests and distinct possible
payments separately. Accounting chooses a [write set](../../crates/millrace-accounting/src/postings.rs)
at run creation and keeps the latest committed decisions alongside the
request cursor. The runtime exposes their identities through a borrowed
trace. Only a commit advances that cursor or publishes the new decisions.
Only the runtime owns the live ledger and combines publication with queue
advancement, claim discharge and new notices. Each run borrows the plan
and reserves buffers before staging. Lowering orders conditional routes
once and links each to its claim. The [runtime index](storage.md#three-sources-of-scheduled-work)
records which slots fired. Accounting supplies the committed occurrence
instant. Recipient views reconstruct deliveries on demand.

Numerical roots still compile independently. A host-driven root can reuse
one bound simulation for repeated checks. The [joint attempt](execution.md#a-numerical-check-in-a-settlement-batch)
holds provisional outputs and the payment write set together. The
runtime publishes them without callbacks or fallible arithmetic. The
backend contract and result protocol are unchanged.

### Exact replay in M2.3

The [runtime](../../crates/millrace-runtime/src/replay.rs) binds a
validated calendar, openings and optional prepared numerical model to
an experiment revision. Replay-enabled runs own both publications and
record only the additional commands and numerical evidence needed for
[exact reconstruction](restore.md#checkpoint-format-v1). Ordinary
settlement runs and simulations still operate without a journal.
Accounting exposes committed balances and successful delivery identities
for verification. Only the runtime can advance the replay cursor.

### Reusing committed work in M2.5f

The runtime owns the [live branch boundary](restore.md#live-branches-in-m25f).
Storage copies typed columns and fixed-capacity publication buffers.
Accounting copies a committed book with fresh posting scratch. The
scheduler owns cursor and pending-effect copies. The backend creates an
independent worker from the same prepared program. A live branch point
retains its source by borrow, so it needs no snapshot cache or eviction
policy. The protocol continues to compare selected decision evidence
without depending on journal layout or replay state.

### Scheduled advances in M2.4

An [advance rule](../../crates/millrace-model-ir/src/ledger.rs) names
an offer use, an observation guard, accounts, principal identity,
response delay and route. The runtime evaluates the checked guard at
offer delivery and stages any request for the next batch.
Accounting reconciles the proposed transfer with ordinary
claims using opening balances. The runtime commits both sides of the
principal, cash, queue consumption and any numerical check together.

M2.5a makes the [ledger](../../crates/millrace-accounting/src/ledger.rs)
the sole owner of its [principal state](../../crates/millrace-accounting/src/loans.rs).
An advance slot selects a rule in the shared plan. Two ledgers using that
plan cannot exchange their principal state. Only a successful `Postings`
can publish its approvals. Dropping it abandons both sides. The runtime
owns the request lists and decides whether to consume the transaction.

The [worked model](execution.md#scheduled-advances-in-m24) supplies
timing, currency and amounts. The engine has no C7 or deadline constant.
The fixed response rule is narrower than a general policy language.
New lending policies need explicit authored guards and effect rules.
A backend cannot accept offers or advance settlement on its own.

M2.5b keeps [schedule shape and time bounds](storage.md#settlement-scheduling-in-m25b)
in the immutable plans. These facts follow from structurally checked
tables. Accounting still checks payments when the time bounds overlap.
Only the runtime knows which notices were issued and which are due.

### Advance policies in M2.5d

The [checker](../../crates/millrace-type-checker/src/advance.rs) binds
the policy reader to the offer recipient and accepts only a one-batch
delay. It shares balance permissions with scheduled checks. Conflict
validation and execution use the same [checked successor](../../crates/millrace-symbols/src/event.rs).
[Lowering](../../crates/millrace-lowering/src/ledger.rs) resolves each
guard to a notice slot or two money reads. This is the entire policy
input surface.

The [evaluator](../../crates/millrace-runtime/src/settlement/policy.rs)
sees the checked rule, committed balances and issued notices. The
[queue](../../crates/millrace-runtime/src/settlement/draws.rs) asks
whether each due rule permits a request and rotates the accepted slots
on commit. A new combination of declared observations changes model
data alone. Extending the set of predicates requires validation, lowering,
evaluation and replay identity. Extending time requires a separate
[scheduling review](execution.md#advance-guards-and-timing-in-m25d).

### Scheduled observation bindings in M2.5c

The [type checker](../../crates/millrace-type-checker/src/observation.rs)
resolves the selected root's trigger, reader and typed input origins.
[Lowering](../../crates/millrace-lowering/src/lower.rs) preserves the
input uses and produces account slots and first-use column order.
The VM sees the same typed columns as before. No backend can read the
ledger or choose an activation.

[Context construction](../../crates/millrace-runtime/src/replay/observation.rs)
checks the independently prepared numerical and settlement plans
together. This prevents a stale slot or changed permission from
authorising a read. The runtime gathers only the scheduled inputs
at the [delivery boundary](execution.md#scheduled-checks-in-m25c).
Live execution and reconstruction use the same pre-state and publication
path. The privileged trace links the result to the plan, delivery and
frozen values. Recipient views remain unchanged.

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

The [CLI presentation contract](cli.md) defines one-shot command output.
Study execution reports semantic phases and counts. The driver applies
budgets and owns checkpoints. Human and machine renderers consume the same
borrowed observations. The private Host v1 protocol retains its independent
framing, sessions and permission checks.

Define schema versions, compatibility and unsupported-feature diagnostics
independently of Rust object layout. [Result datasets](datasets.md)
use typed column batches and publish Parquet by default or CSV on request.
The private host keeps JSON framing. The simulation engine and compiler
IR have no dependency on either file encoder. The writer may block after
a successful transition. It cannot change the run's selection, information
access, retention policy or replay state.

[Host v1](host.md) implements a private command pipe and an embedded
editor endpoint. The host checks grants, pins immutable revisions and
records accepted changes. It delegates every economic transition to the
runtime. A worker per active revision shares prepared VM code and
scratch across serial commands. Viewers request snapshots or pages of
already committed history. The host owns byte admission, read cancellation,
retry identities and recovery. The runtime prices staged history before
commit and validates economic images. It has no client or journal format
dependency. The last run release frees the revision executor while
saved branches retain their source and command ancestry. See the
[host trust boundary](host.md#transport-and-trust-boundary) and
[capacity limits](host.md#recovery-and-capacity).

[Studio](host.md#study-editor) edits pinned source through Host v1. A
baseline is a revision identity even if no simulation has run. The Rust
study service classifies the finding once for both clients. Partial proof
steps remain inspectable. Source annotations describe the proof and stay
outside comparisons of its structure. Studio requests pages, retains
the active view and formats host evidence. It never replays a kernel,
reconstructs private state or decides a comparison locally.

### Inspecting a committed decision

[Result v1](results.md) borrows the latest committed columns and the
run's own plan. After every block succeeds, storage captures the selected
input values once in result order before publication. Fixed bindings stay
in the plan. This bounded evidence survives edits, failed activations and
scratch replacement. The next successful commit replaces it.

Only an explicit request for one decision invokes the pure expression
evaluator. It walks the plan with an explicit stack and memoises actual
reads and results, including the guard and only the arm taken. The
protocol checks every replayed root against the commit before returning
an explanation. Stable input, expression and root references replace
plan slots at the client boundary. Neither the VM nor the runtime
depends on the protocol or performs client formatting.

### Comparing evidence in M2.5e

The [runtime](../../crates/millrace-runtime/src/replay/trace.rs)
compares privileged settlement effects and separately projects a
single reader's delivered inbox. Both derive notices from the same
route and committed payment. The [protocol](results.md#comparing-one-premise-in-m25e)
checks a named intervention and compares verified realised steps on
demand. The execution plan supplies stable observation identities for
both paths. No comparison state enters the VM, journal or recipient
handle.

Pure callables share the Expression IR routine representation across frontends.
Symbols own structural types and lexical scopes. The type checker validates
typed operands and definite assignment. Execution lowering produces explicit
jumps and bounded loop operations. The bytecode emitter, verifier and VM
prepare these separately from register storage, call frames and solution
evidence. The frontend coordinates constant evaluation via the same passes
and VM.

The model interface distinguishes exact arithmetic plans from general
pure computations. The former use the existing symbolic graph and batch
backend. The latter use Expression IR routines for demanded definitions,
including port reads and model checks. Topological ordering determines
binding, never eagerness. One activation shares memoised definitions and
one budget across selected results. A normal function has no enclosing
member scope. The immutable bytecode image can supply independent workers.
The `ModelProgram` facade exposes both plan types. Only a scalar plan may
be submitted to the affine analyser. The first general computation backend
is the procedure VM. It runs one activation at a time.

### Model selections and interpretations

[Model handles](interpretations.md) are indices into immutable routines plus
any supplied arguments. Symbols own the structural signatures. The binder
resolves the instance scope and ordinary handler identities. The type
checker propagates open ports and possible targets, specializes the
reachable semantic routines and checks the resulting program. Lowering
assigns addressed draw ports. The runtime owns replay and the scheduler.
The VM can request a primitive by port. It cannot choose a stream.
Studies own bounded finite enumeration and streaming sample folds.
Domain handlers remain Millrace library functions. The optimizer handles
records, known calls and short circuits before repeated numerical execution.

## AR08. Rust workspace boundaries

Each component below owns its implementation from the first milestone
that uses it. Create its crate under `crates/` with the first working code.
Leave future crates absent. Temporary consolidation across these boundaries
is prohibited. If ownership needs to change, revise this contract and the
[implementation plan](../contributing/implementation.md) together.

[Repository tasks](../contributing/xtask.md) live in `xtask/` and use development tools
under `tools/`. Keep them outside the product dependency graph. No package
under `crates/` may depend on them.

For [function sampling](../language/functions.md#f6-innovation-bindings),
the binder checks the ordinary call and connects formal inputs to named
innovations in model IR. The frontend resolves component keys once per
plan. Creation uses the stochastic crate directly. Occurrence demands
carry typed draw ports in execution IR and obtain their addressed values
through the runtime input view. The VM runs the same pure routine for
sampled and explicit calls. It owns neither a generator nor a catalogue
of source functions. The embedded [samplers](../../stdlib/README.md#probability)
use the same declarations, contracts and calls as user code. The receiver
type selects the methods of an interpreted law. Neither a new distribution
nor a method named `mean` needs a compiler registration.

#### Mixed populations and singleton institutions

In a [mixed economy](../../examples/sundvik/README.md), the checker
requires individual legal parties for each desk and workshop, including
dormant services. Lowering remaps account, custody and mandate references
once through the population layout. Desk and workshop indices remain
stable. Only managed order commands select the issuing member's mandate
at dispatch. No per-household copy of a credit agreement is implied.

#### Composing economic models

The binder orders instances with other dependencies and resolves their
private scopes against the symbol index. Model IR records the selected
definition, use site, lifetime and output entries for each path. The
routine graph shares direct typed inputs where no boundary check is
required. Instance outputs use the enclosing activation's memo table.
Child states occupy ordinary state columns. A handler's advance selects
ordinary guarded transition proposals and adds no scheduler or VM opcode.

The frontend specializes a role by mechanism identity and the ordered map
of selected child definitions. Share its compiled plan across matching
installations and lanes. Include the choice in the checkpoint identity.
A replacement cannot modify the common declaration. Track the active
expansion path to diagnose cycles. Size composition by the demanded
instances. Exact flat arithmetic selections keep their existing symbolic
graph. Composed models currently use the procedure path for evaluation.

#### Simulation experiments

The parser retains the distinct written forms of records and interventions.
The binder resolves units through the symbol index and keeps source sites
for each constructor field. The frontend projects an
[annual experiment](../language/deployments.md) into the same typed job and
policy as an external selection. Both go through service, authority, clock
and observation validation before execution lowering. Calendar expansion
is bounded before allocating each replay vector. The engine receives ticks
and indexed services and never evaluates calendar rules at dispatch.

The CLI discovers imported sibling files and chooses the experiment,
replicate and horizon. Emitting a resolved job is optional. Baseline runs consume the typed job directly.
Policies use the existing in-memory value projection for scalar changes.
Neither path reads or writes an intermediate job file.

#### Bundled standard library

The [frontend build script](../../crates/millrace-frontend/build.rs)
invokes the host parser, binder and type checker over the [standard library](../../stdlib/README.md).
Cargo owns invalidation. The resulting lossless green blocks and typed
routine bodies are internal to that build. Source packages remain source
and cannot supply compiler caches. The frontend shares green blocks and
attaches an image only to its matching embedded document.

The [symbol catalog](../../crates/millrace-symbols/catalog/recognized.mrdef)
supplies both the qualified identity and the declaring module for each
compiler-known library symbol. Use `known::names` for identity checks and
`known::providers` for module lookups. The timestamp binder resolves zone
labels in the module declaring `ZoneName`. The host reads UTC conversion
data from the module declaring `UtcRules` and verifies the shipped
providers before decoding pricing records. Moving a family changes
its paths in the catalog without adding a lookup to numerical execution.

The binder links a reachable body by its qualified declaration identity.
Its local callee indices and statement spans are relocated to the current
specialisation table and source revision. The type checker validates
the assembled program before lowering. User sources, edited documents,
module dependencies and generic instantiations retain normal workspace
binding. The [repository task](../contributing/xtask.md#build-and-check-the-standard-library)
delegates to Cargo and the ordinary CLI. No product crate links xtask.

### Implemented components

| Crate | Responsibility |
| --- | --- |
| `millrace-core` | Stable identity types and shared indexing primitives |
| `millrace-source` | Shared UTF-8 source snapshots, byte spans, revision identities and lazy editor indexes |
| `millrace-rational` | Bounded, reduced fractions and checked arithmetic shared by symbol unit powers and the numerical kernels. Only numerical consumers enable decimal parsing. This leaf keeps symbols independent of runtime numbers and arrays. |
| `millrace-symbols` | Declaration identities, symbol scopes, exports, generic parameter bindings and type instances, structural and named types, normalised unit maps, axes, domains, bindings, logical instants and their successor, event types, compact delivery payloads, observation sources and typed role and link contracts |
| `millrace-diagnostics` | Shared diagnostic codes, outcomes, references to definitions and uses, and optional source maps. Domain passes own the checks and supporting evidence. |
| `millrace-expression-ir` | Pure operators, operands, branches, expression data, response policies and their bindings |
| `millrace-assumption-ir` | Revisioned binding and constraint declarations, output scopes, historical rules, visibility, provenance and catalogue storage |
| `millrace-model-ir` | Economic model data, typed model interfaces, expression roots, scheduled checks, inboxes, occurrences, deliveries, claims, advance guards, response delays authored subsystem networks and declarations for intervention arms and committed series |
| `millrace-model` | Rust builders for the shared semantic IR |
| `millrace-dependency-analysis` | Reachable output and predicate dependencies, first uses, topological order and cycle detection |
| `millrace-assumption-resolver` | Pinned binding and constraint resolution and guard applicability for one snapshot. Indexed interval validation, effective selection by both clocks and scope, and evidence dependency closure |
| `millrace-assumption-solver` | Independent requirement proofs, contradictions, known faults and deferred checks. Joint bounds on shared operands and ordered pairs. Budgeted finite quantification, definedness and packed truth partitions. |
| `millrace-type-checker` | Scalar plan signatures, operator signatures, predicate and guard types, units, access, observation, schedule, ledger and series validation, stable key validation, joint equation dimensions, network wiring, multiplicity, conversions and certified selections |
| `millrace-value-analysis` | Conservative value facts and access to their operands and premises |
| `millrace-symbolic-analysis` | Guarded threshold derivation, arithmetic bounds and open predicates over validated semantic selections. Checked rational rewrites and one-sided sensitivities. |
| `millrace-hypotheses` | Study outcome vocabulary. Complete threshold partitions, premise status, dense subset classification, resumable minimal support search and deletion witnesses. Wide support search and proof replay. Budgeted threshold discovery, typed multiaxis cuts, ranking and local search cursors. |
| `millrace-execution-ir` | Immutable real kernel specialisations with operation sites and dependency masks, numerical, calendar, occurrence and settlement plans, dense route identity tables, history requirements, integration groups, structural checks, destinations, input contracts and network plans |
| `millrace-lowering` | Execution lowering of a validated semantic selection, including observation and guard slots, history dependencies, linked process components, hierarchy intervals and population response indexes |
| `millrace-compilation` | Compilation entry points and pass orchestration, scenario and migration fingerprints, typed memoisation and cancellation |
| `millrace-numerics` | Checked integer, rational, real and complex arithmetic, typed strided arrays, contractions and reusable linear factors with rank and residual certificates. Exact bounded joint search and admissibility tests. Representation admission, bracketed roots, quadrature, Fourier grids, parabolic evolution, constrained estimation, minimisation and Monte Carlo statistics. |
| `millrace-control-flow` | Procedure write analysis and proofs of demand-preserving loop invariants |
| `millrace-native` | Bounded Rust source generation, LLVM batch specialisation for real kernels, linked scalar kernel validation, binding and private output staging |
| `millrace-backend` | Preparation and worker contracts, typed borrowed batch views, scratch requirements and kernel errors |
| `millrace-bytecode` | Typed instructions, physical register layouts, immutable program tables and source maps |
| `millrace-bytecode-emitter` | Guarded scheduling, typed instruction selection, liveness and physical register allocation |
| `millrace-bytecode-verifier` | Register initialisation, bounds, types and control-flow verification |
| `millrace-vm` | Demand-sensitive real kernel evaluation, forward and reverse products, verified batch kernels and typed procedure images, worker storage, bounded calls, loops, constant evaluation and solve evidence |
| `millrace-results` | Typed result schemas and reusable column batches. |
| `millrace-export` | Dataset projection, selection, writer contracts and publication. |
| `millrace-export-csv` | CSV encoding of typed result batches. |
| `millrace-export-parquet` | Parquet encoding with Snappy compression and exact logical types. |
| `millrace-storage` | Typed population columns, instance IDs, block views, result buffers and private copies for live branches. Per-run relationship indexes, activity intervals, membership and touched slots. |
| `millrace-accounting` | Opening balance binding, [mandate, revolving credit and workshop journals](institutions.md), ledger state and committed copies, settlement rules, loan servicing, custody, supply, collateral, reciprocal obligations, dated conversions, checked postings and reconciliation |
| `millrace-markets` | [Venue rules](markets.md), [managed quote pairs, IOC and public prints](institutions.md), indexed order books, price-time matching, auction allocation, trade obligations, stable fill IDs, live venue queues and due clearing sets. Proposes entries and notifications to the runtime. |
| `millrace-runtime` | [Shared scratch limits, partition scheduling, checkpoint exchange and publication](scaling.md), per-run workers, observation gathering, activation, atomic publication, discrete time, external calendars, conditional notices, guard evaluation and draw requests, fixed and moving calendars, occurrence cursors and residual hazard, cancellation, synchronized component advances, history expiry, checkpoints, [settlement archive cuts and readers](trade-archive.md), live branches, exact recovery, privileged trace and recipient inbox comparisons. [Network](network.md) dispatch, committed edits, stock-flow reconstruction and migration. |
| `millrace-stochastic` | [Addressed realisations, path refinement, law and integration compatibility and custom process contracts](dynamics.md) |
| `millrace-expression-evaluator` | Pure, demand-driven evaluation of a plan for one set of bindings, including realised dependencies |
| `millrace-studies` | Authored surface fitting and protected validation, selected scalar and procedure activations, fixed-input obligations, case scheduling, threshold queries, checked study reports, exact joint law checks, support evidence, retention admission and grid discovery. |
| `millrace-experiments` | Projection of committed simulation data into typed result tables. [Passive series plans, reducers and restart state](series.md). Single-decision design checks, dependency and cancellation warnings, paired runs, recorded trials and proof applicability. Independent replication units, variance reduction, shared maturities, noise-aware searches and streaming stochastic comparisons with paired and independent interventions. Checked period totals, paired errors and substitution criteria. Resolution comparisons, distribution bounds and first trace differences. Bounded multi-arm plan sharing, sampled divergences, vintage joins and holdout scoring for independent decisions or blocks. |
| `millrace-protocol` | Versioned result views, decision explanations, reusable comparison scratch, session-bound research envelopes and versioned JSON export. Host v1 frames, typed commands and Rust client. Shared type, study outcome, scalar and annotated proof encodings and one-shot workflow frames. |
| `millrace-host` | Session authority, byte admission, command transport, recovery, snapshot staging and sealed bundle transport. Research hosts supply the trusted journal directory and cancellation signal. The frontend verifies the recomputed report. Experiments own the exposure decision and conditional score. |
| `millrace` | Public Rust API, assembly, examples and integration tests |
| `millrace-base` | Read-only cancellation, persistent paged directories, compressed radix indexes and persistent insertion order. No economic IDs, filesystem or language dependencies. |
| `millrace-messages` | [Fluent catalogues](diagnostics.md), locale selection and typed rendering for Rust, CLI and editor clients. Client adapters own layout and protocol fields. |
| `millrace-syntax` | Lossless immutable green nodes and tokens, trivia, recovery structures and lazy typed red views |
| `millrace-parser` | On-demand lexer, cursor, recursive descent, recovery and incremental reparsing |
| `millrace-frontend` | Text query storage, parser and binder orchestration, source projection, study generation, expression origins and formatting shared by CLI and editor. Research manifest binding and generated-source replay. [Policy jobs](cli.md#paired-simulation), paired VM orchestration and committed decision alignment |
| `millrace-lsp` | Language Server Protocol adapter, workspace folders, disk snapshots and open overlays, versioned diagnostics and cancellable editor queries. Embedded host for pinned studies and historical navigation |
| `clients/vscode` | Trusted local editor activation, server lifecycle, file notifications and read-only library documents. The extension ships the matching server and delegates language semantics to Rust. |
| `millrace-binder` | Collect source declarations, resolve names and imports into the scope tables owned by `millrace-symbols` and lower to semantic IR. Keep syntax ordinals and occurrence mappings here. |
| `millrace-optimizer` | Real procedure specialisation, plan-bound affine proposals, bounded exact simplification, demand liveness, common work, origin maps and dependency-checked reuse of constant facts across revisions. Semantic validation independently derives the relation against the original selection. |
| `millrace-cli` | Clap command schema, input and output adapters, codespan-reporting and JSON Lines diagnostics. Select and prepare models through the public Rust API. Own terminal progress, human reports, one-shot result streams and command guidance from cached declarations. Keep source, package and private host channels separate. |

The [dynamic execution path](dynamics.md) keeps declarations in Model IR,
reads and proposals in Expression IR, and units and law descriptors in
Symbols. The type checker validates every port and effect. Lowering consumes
a validated scenario and constructs immutable dispatch tables. The VM
implements the backend contract over borrowed authorized inputs. It cannot
inspect the scheduler. The runtime alone freezes due work, requests noise,
coordinates trials and publishes the accounting transaction. M2 remains
the independent fixed-calendar control.

The [M10.5 economy design](economies/ir.md) maps actor definitions,
owner sets, typed links, clock dependencies and observation requests
to these existing boundaries. It separates reusable semantic definitions,
immutable execution tables and mutable run columns. The [occurrence scheduler](economies/ir.md#conditional-arrivals) uses
that split. Model IR owns trigger declarations and resolved schedules,
dependency analysis finds coefficient ports, and lowering emits shared
cursor ranges and reverse dependencies in Execution IR. Only the runtime
owns live deadlines and residuals. The VM evaluates pure coefficients
and conditional mark transforms through the kernel interface.

### Planned components

Add each crate with its first implementation. The direct binding design
retires the planned `millrace-bound-tree` and `millrace-semantic-lowering`
packages. Neither shipped. Keep all existing ownership boundaries.
Extend the relevant IR owners with data and the pass owners with behaviour.
Put program composition and model instances with model declarations,
function bodies and calls with expression definitions, and shared
signature types in symbols. Keep scenario and study declarations in
data-only modules of `millrace-model-ir`, separate from experiment
execution and search. Use IDs across domains. Review an independent
consumer or dependency constraint before splitting another crate.

| Crate | Responsibility |
| --- | --- |
| `millrace-codegen` | Code generation work demonstrated to be common to backends |

#### Empirical data and hybrid modelling

[M10.6](empirical-data.md) separates capture from consumption. See the
[measurements](../benchmarks/history.md) for shared
input storage and the result layout comparison.

| Owner | Responsibility |
| --- | --- |
| `millrace-data` | Shared snapshot identities, schema mappings, typed column views, eligibility indexes and batch access contracts where independent consumers need them. |
| `millrace-import` | Prepare authorised snapshots, validate mapped batches and plan bounded reads against provider capabilities. |
| `millrace-import-parquet`, `millrace-import-csv` | Decode physical formats and implement the reader contract. Keep these dependencies outside the compiler, runtime and kernels. |

Symbols retain language types. Model IR records dataset declarations,
study bindings and stable references to query expressions and assumptions.
Validation selects permitted reads. Execution lowering produces typed
operations over prepared sources. The runtime owns decision time, cursors,
pending observations, random draws, rollback and committed advances.
Keep provider I/O outside numerical kernels. Share immutable data across
paths without sharing a participant's authority or a run's mutable cursor.

Extend the existing numerical, experiment, study and result owners for
fitting, sample selection, validation and evidence. Keep one point-in-time
selection rule across research and simulation. The CLI and host assemble
adapters and expose authorised results. Keep exact typed columns and
compact validity masks internally. Borrow compatible buffers at exchange
boundaries. Result batches that store nulls per cell require conversion
before exposing a dense array with a separate validity bitmap.

### Edition 1 types and linear algebra

Symbols own nominal declarations, generic parameters, canonical unit maps,
scalar domains, shapes and ordered axes. Type checking owns compatibility,
substitutions, constructor obligations and residual shape checks.
Source and library declarations give [finance](../../stdlib/std/finance.mr)
its vocabulary. Do not extend the fixed prototype operator table for
each industry. Preserve runtime authority checks for opaque accounts.

Expression IR retains array operations and solve identities. Execution
lowering carries validated shapes, numerical policy, checks, result uses
and evidence locations. Numerical implementations live in numerics and
kernel backends. A factorisation is reusable only for the same coefficient
data, axes, policy and valid lifetime. Account for workspace and replay.
Keep [S6–S9](../language/solve.md) observable through every lowering.
Replacing a solve by an inverse or changing numerical rank to accelerate
it is invalid.

### Numerical computation

The [computation contract](computation.md) crosses existing crate boundaries.
The frontend selects a procedure. The optimiser specialises it into a
validated execution IR kernel. The VM owns worker-local values and
derivatives. Native emission consumes the same kernel. Numerics owns
deterministic solvers, grids and admissibility checks. Experiments owns
sampling units, coupling, comparison and verification. Studies connects
residuals to protected data. The host resolves canonical library records
and returns typed fields to the ordinary CLI renderer and dataset writer.

A selected kernel carries source sites and argument dependency masks.
Comparisons may feed assertions and explicit indicators only. Independent
workers share immutable plans and prepared Fourier geometry. Parameter
values, checkpoint buffers, path state and solver scratch stay local.

### Frontend dependency boundaries

Apply the [frontend contract](frontend.md) from M4.2a. Extend the existing
source, diagnostics and compilation crates in place. Source owns shared
snapshots and lazy indexes alongside borrowed views. Diagnostics owns
persistent bags and structured evidence. Messages consumes diagnostics.
No semantic pass depends on message rendering or a selected locale.
Preserve [typed evidence](diagnostics.md) through query caching and
cross-module forwarding. Keep translated sentences out of error types.

Compilation owns shared query coordination and semantic compilation.
It accepts IR independently of text. Frontend owns text workspace snapshots,
revision dependency validation and concrete source queries. It depends on
compilation and the text components.
It keeps parser-specific keys, values and recovery data out of semantic
crates. CLI and LSP share that adapter. Neither implements a separate
binder or checker. Register concrete queries with their first consumers.

Base stays independent of core. Keep general indices and stable economic
identities in core. Adopt [Bray utilities](frontend.md#foundation-utilities)
selectively. Package and file publication dependencies belong at the
client boundary. No editor, protocol or filesystem dependency may enter
the evaluation kernel through a utility crate.

### Compiler naming rules

A reader importing two compiler stages into one module must be able to
identify each representation from its type name. Apply these rules to
public APIs, internal pass boundaries, examples and tests. The planned
names below guide future work. Introduce them with the relevant feature.

| Role | Naming rule | Examples |
| --- | --- | --- |
| Rust authoring | Name the object being built and end with `Builder` | `ModelBuilder` |
| Syntax (planned) | End a syntax node with `Syntax` | `ExpressionSyntax`, `BinaryExpressionSyntax` |
| Symbols | End declaration symbols with `Symbol`. Name structural types by meaning | `InputSymbol` (planned), `QuantityType`, `ValueType` |
| Semantic IR | End a semantic node with `Ir` | `ModelIr`, `ExpressionIr`, `OperandIr`, `InputIr`, `AssumptionIr` |
| Analysis | Name the subject and the scope of any guarantee | `ExpressionDependencyGraph`, `ResolvedInput`, `ValidatedModelSelection`, `ValueFactTable` |
| Compilation (planned) | Reserve `Compilation` for the session coordinating passes | `Compilation`, `CompilationUnit` |
| Execution IR | Use `ExecutionPlan` for numerical work, `SchedulePlan` for a calendar and `SettlementPlan` for a ledger with a calendar. Include `Plan` in part names. | `PlanStep`, `PlanOperation`, `PlanOperand`, `PlanOutput`, `DeliveryPlan` |
| Bytecode | Start backend-specific types with `Bytecode` | `BytecodeProgram`, `BytecodeInstruction` |

- Qualifiers such as `Validated` need a subject. `ValidatedModelSelection`
  covers only the requested roots and their reachable definitions. A
  different selection from the same `ModelIr` may fail validation.
- Keep shared identities and concepts stable across passes. A `PlanStep`
  retains its source `ExpressionId`. Its `PlanStepId` is local to one plan.
  Use `BinaryOperator` wherever the operator has the same meaning.
- Name functions with a verb and subject. Use `resolve_input`,
  `validate_outputs`, `analyze_values` and `compile_output`. Name the
  destination of each lowering, such as `lower_to_semantic_ir` (planned)
  and `lower_to_execution_plan`. Keep transformation names distinct from
  queries such as `selection.expression_type(id)`.
- Let a typed receiver supply context for conventional methods such as
  `ModelBuilder::new`, `ExpressionIr::binary` and `ValueFactTable::get`.
  Keep the representation visible in imports and re-exports. Avoid
  shortening distinct types to a common `Expression` or `Value`.

### Dependency rules

- Symbol data must be usable without syntax, binding or checking. Represent
  structural quantities even when no declaration names the type. All type
  relationships are checked by the type checker.
- The binder consumes syntax and constructs symbols and semantic declarations.
  Keep the lexer inside the parser crate. Semantic passes depend on neither
  syntax nor binding. The binder cannot decide economic validity.
- The [architecture test](../../crates/millrace/tests/architecture.rs)
  checks transitive workspace dependencies from Cargo metadata, including
  build dependencies. Run `cargo test --locked -p millrace --test architecture`.
  Test-only dependencies may assemble the public API. The textual frontend
  uses the owning crates directly in production.
- Keep `millrace` focused on re-exports, assembly, examples and integration
  tests. Inner crates never depend on it. Put the model builder in
  `millrace-model` and the compiler entry point in `millrace-compilation`.
  The model and plan must each build independently of the compiler and
  of each other.
- Keep common IDs and value types below the components that use them. Put
  cross-references between expressions and assumptions behind typed IDs.
  Resolve them in model validation. Avoid cyclic crate dependencies.
- Keep parsing, syntax trees and source emission in the textual frontend.
  The model, analysis, compiler, plan and runtime must build without
  the parser.
  Resolve source locations through shared identifiers outside numerical
  kernels.
- The compiler consumes the model and produces the plan. Analysis may
  supply justified transformations. The runtime can execute a prepared
  plan without a compiler or symbolic analyser in its evaluation loop.
- Keep the pure expression evaluator independent of the VM, mutable run
  state and scheduling. Share numerical semantics across implementations
  and test them against independent examples. Separate control-flow checks
  on guarded paths from economic dependencies across mechanisms and time.
- Each backend owns its instruction selection. Keep the bytecode format,
  emitter, verifier and interpreter independently consumable. Introduce
  shared code generation only for responsibilities common to backends.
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
| Change any route from an input to a finding | Apply the [experimental safety controls](experimental-safety.md#adversarial-conformance). Compare permissions, obligations, scoped trust, uncertainty and claim strength across frontends, plans, execution, restore and export. |
| Change binding | Compare reordered declarations, missing names and original use locations. Measure full and incremental construction work and retained storage. |
| Rewrite a plan | Compare the unchanged plan and the new revision at branch and arithmetic boundaries, including competing faults. Recover every contributing use after fusion and splitting. |
| Return an execution finding to research | Change one supporting premise and require independent revalidation. A plan-only discovery cannot silently widen the claim. |
| Change semantic analysis | Compare direct IR and builder diagnostics. Verify shared expression identities, independent selections and the premises behind derived facts. |
| Generate a prediction | Recheck both sides in the original model and the emitted proxy. Preserve negative results and refuse future data. See the [research contract](research.md). |
| Add a frontend | Equivalent definitions yield the same bindings, equations, assumptions, dependencies and economic diagnostics, each tied to its own sources |
| Add textual input and output | Emit a generated model, read it back, compare its meaning and reproduce the decision under the same run contract. Apply the [language checks](language.md#acceptance-checks). |
| Prepare a backend | Reject incompatible plans and unsupported modes before execution, with stable source references |
| Replace the VM | Run identical plan inputs through a second implementation using the same runtime and compare outputs, effects and diagnostics |
| Change vector width | Exercise empty, single, partial, dense and sparse selections. Inactive division by zero remains unevaluated. |
| Optimise the order calculation | Reproduce the [lot thresholds](expressions.md), including exact boundaries, and recover the original assumptions |
| Change a specialised assumption | Invalidate dependent artefacts. A compatible runtime-only parameter change reuses the plan. |
| Reorder workers or split a batch | Recover the same withdrawal decision and meet the declared replay guarantee |
| Resume a run | Recreate scratch and backend artefacts, then recover the pending loan request exactly once in the [funding example](execution.md) |
| Change storage layout or sharing | Compare [storage baselines](../benchmarks/storage.md), construction traffic, live bytes per owner, retry costs and economic results with one and multiple live runs |
| Grow the population | Measure sparse visits, dense throughput, allocations, capacity and peak memory using the [performance probes](performance.md) |
| Attach, stall or disconnect a GUI | Preserve economic outcomes, observation permissions and required trace coverage |

For the first prototype, demonstrate the backend boundary with a small
independent reference evaluator or test adapter. Compare its results against
hand-calculated examples as well as the VM. Before adopting a native backend,
run the same conformance cases under each supported numerical mode. Check
the first divergent operation and economic commit on failure. Report cold
preparation cost separately from repeated execution.

The [M1.3.6 suite](../../crates/millrace/tests/reference/conformance.rs)
partitions identical selections at different worker capacities. Check each
backend against independent answers before comparing the two. A failed
call must preserve the destinations and identify the same selected
instance and authored operation. Resolve its inputs back to their
assumption revisions. The [allocation probe](../../crates/millrace/tests/reference/allocations.rs)
runs in its own process to isolate allocator traffic from the test harness.
See the [measurements](../contributing/implementation.md#m136-verification).

The [implementation roadmap](../contributing/roadmap.md) applies these checks to each
new capability. The M1–M3 evidence remains the regression baseline.
