# IR and execution plan for sustained economies

[Language semantics](semantics.md) · [Architecture contract](../architecture.md) ·
[Performance rules](../performance.md) · [Acceptance plan](README.md)

Proposed type names describe responsibilities. They do not promise a
public Rust ABI. Extend the existing two lowerings. Keep one scheduler,
one economic transaction and the VM default. Neither the parser nor
the backend decides which order receives a fill.

## Implemented in M10.5a1

[Creation and ownership IR](../../../crates/millrace-model-ir/src/economy.rs)
stores one creation graph per actor definition and a separate graph
for scenario arguments. Symbols identify reusable definitions. Each
installation retains its own source site. The checked singleton query
materializes fixed values and local resource references in `EconomyIr`.
The [run selection](../../../crates/millrace-frontend/src/dynamics/selection.rs)
matches named grants, validates arguments and projects the original
scalar scenario. Endpoint schemas are shared by installations. Inspect
them through `Simulation::endpoints`. State labels include the role.
Generated names and configuration maps stay outside the event loop.

## Implemented in M10.5a2

`PopulationIr` retains link paths and creation demands for starts.
`EconomyIr` carries the same links and evaluated initial values. Both
source and Rust selections check nominal endpoints and account paths.
`HandlerIr` groups payload scope, entry and exit contracts, guard
captures and proposed effects. One event demand can feed multiple links.

[Demand lowering](../../../crates/millrace-frontend/src/dynamics/demands.rs)
assigns flat result ranges, including one contiguous range per event.
A predicate can refer only to an earlier guard. The VM uses one cache and
work budget per evaluation. It reads through the runtime's frozen ports
only when demanded. Inactive results are absent and a skipped inner
predicate is false. Explanations capture actual reads. A connection has
a distinct causal route with a shared destination kernel. The queue,
conflict checks, ledger, rollback and checkpoint format stay in the
existing engine.

This layout intentionally pays per explicit singleton. The a3 population
representation must share layouts and store member values in bulk.
The remaining tables describe the design target.

## Where the representations change

| Boundary | Today | Proposed change |
| --- | --- | --- |
| Syntax and symbols | Lossless green trees, red positions, lazy queries, [TokenKind](../../../crates/millrace-syntax/src/token.rs) | Add nodes for the [overlay](syntax.ebnf), contextual token kinds and recovery at the next member. Keep actor, role, endpoint, process, law, group and resource symbols and scopes in Symbols. |
| Binding | [Frontend connection](../../../crates/millrace-frontend/src/dynamics.rs) associates a bound activation with job slots | Resolve template and instance paths in Binder. Preserve declaration, inclusion, individual uses, capability requests and source spans. Import existing jobs through an adapter. No source-specific scheduling. |
| Model IR | [ScenarioIr and ActivationIr](../../../crates/millrace-model-ir/src/dynamics.rs), [NetworkIr](../../../crates/millrace-model-ir/src/network.rs) | Represent templates, population domains, creation graphs, owned endpoints, schedules, processes and service instances symbolically. Keep deployment pins separate. |
| Expression IR | [ReadIr, ActionIr and EffectIr](../../../crates/millrace-expression-ir/src/dynamics.rs) plus typed computations | Extend symbolic reads, scoped draw demands, guarded proposals and typed sends. Preserve ordinary typed expression and procedure graphs. |
| Validation | Type checker, assumptions and existing economic validators | Check all endpoints, ownership and units before specialization. Produce a validated selection and evidence for admissible schedules, effects, coupling and observation. |
| Execution IR | [DynamicPlanTables](../../../crates/millrace-execution-ir/src/dynamics.rs) with flat dispatch, history and integration plans | Lower shared handler programs, family layouts, dependency indexes, clocks, institutional operations and observation plans. Retain the single-instance representation for scalar jobs. |
| Runtime | [Run](../../../crates/millrace-runtime/src/dynamics.rs), Storage, Stochastic, Accounting and Markets | Own mutable lanes, effective topology, occurrence cursors, residual hazards, queues, obligations and commit. Expose bounded evidence through the existing host and protocol. |

## Semantic representation

Use typed IDs into immutable tables. Names live in symbol and diagnostic
tables. Each relation stores origin IDs for the declaration and each
authored use. A type is a reusable definition. A semantic instance is
an owner plus an inclusion path and, when applicable, a membership key
and generation. A slot identifies storage within one lowered plan only.

| Proposed row | Key fields and invariants |
| --- | --- |
| `ActorDef` | Parameter and input signatures, creation DAG, resource sites, role bindings, premises and contracts. Shared across all instances of the type. |
| `OwnerSet` | Inclusion identity, definition, singleton or typed member domain, fixed arguments, calendar and roster identity. Counts and cohorts are case inputs. |
| `ResourceSite` | Owner, type, provider version, opening expression, requested capabilities, lifetime and binding of claims. Access is checked for each use. |
| `RoleBinding` | Owner set, role definition, argument uses, observation bindings and capability subset. An economic role can map to several implementation kernels. |
| `Endpoint` and `Link` | Direction, nominal payload, observation or trigger, information or linear request, endpoint uses, mapping, delay, precedence, visibility and effective interval. Preserve parallel link IDs. |
| `Activation` and `Handler` | State initialization, triggers, local expression roots, guard DAG, preconditions, proposal range and post-state checks. Replace the single implicit trigger plus minute indexing with tagged triggers. |
| `SampleSite` | Law ID and version, parameter expressions, result type, creation or occurrence scope, innovation key projection and coupling. A draw is a demand with identity. |
| `ProcessSite` | Owner, law descriptor, coefficient roots, dependency and timing contract, mark schema, initial state, noise and handler. Cyclic instantaneous coefficients require an explicit joint system. |
| `ObservationRequest` | Target use, observer, case, arm, cadence, interval rule, population, units, reducer and evidence policy. Never an implicit actor port. |
| `RunBinding` | Selected experiment and revision, data and calendar vintages, roster, authority grants, stream mappings, solver controls, horizon, budgets, interventions and retention. Verify the resolved fingerprint before execution. |

A schedule is a tagged trigger, for example `Inbox(endpoint)`,
`Civil(calendar, minute, resolution)`, `Periodic(period, first)` or
`Occurrence(process)`. An initial delivery is a named ingress row.
Legacy jobs with explicit dates, kernels, market operations and slot
references retain their meaning through a validated ID mapping.
Keep the existing Model IR network hierarchy, subsystem boundaries,
response contracts and influence annotations. A network publication
role is a projection of a mechanism's output. Do not equate its current
single publication binding with an entire multi-handler institution.

**One concrete lowering.** In [the cash example](circulation.mr),
`firm.pay.turn` resolves to an endpoint on one role of one owner.
`turn.payer` and `turn.payee` resolve to distinct field uses of that
nominal event. `posted(wallet)` resolves to an authorised read on the
firm's account. The same Payer body serves both owners. The handler
yields independent proposals for its state, posting and hand-off.
Specialize the spending link to a send with a 43,200-second delay and
payload projections [payee, payer]. Map the payment to the same ledger
operation as the [existing job](../../../examples/dynamics/circulation.json).
The next turn survives a refused payment. A failed batch publishes none
of the three. Verify the mapping by meaning before comparing traces.

## Validation and lowering

1. **Collect and bind.** Cache definition-level queries separately from
   instantiation and job resolution. Map types, providers and uses by ID.
   Build creation, instantaneous read and eventual delivery dependencies
   separately. Report cycle paths with locations. A delayed or committed
   feedback edge cannot satisfy an instantaneous read.
2. **Check the semantic selection.** Resolve R1 cardinality, effects,
   units and authority, roster joins, dormant branches, grants and
   calendars. A joint stochastic mark has one declared law. Prove what
   is possible about positivity, integrality, competing writes and
   resource ceilings. Keep guarded runtime obligations with the actual
   reads. A law can be runnable while reasoning about it stays open.
3. **Lower once per applicable layout.** Compile each role and handler
   by definition, specialization and ABI. Reuse typed scalar kernels
   for initialization, guards, coefficients, mark transformations and
   proposed values. Replace paths with typed offsets, range descriptors
   and basis conversions. Build recipient and reverse dependency indexes,
   clock groups, history windows and service destinations. Keep hidden
   capabilities out of scalar bytecode. Link expected and actual
   provider signatures before loading a worker.
4. **Verify the execution plan.** Check slot ranges, masks, provider
   rights, initialization dominance, demand preservation, exclusive
   write sets, stream lanes, handler destinations, resource bounds and
   checkpoint schema. Rerun after optimization. Structural checks on a
   physical plan complement semantic checks on names and economic units.
5. **Execute and observe.** Evaluate only due lanes on a frozen snapshot,
   stage typed effects, arbitrate reservations, settle, check obligations,
   and publish atomically. Invalidate affected future predictions only on
   success. A zero-delay consequence enters the next logical batch.
   Grouping by kernel must preserve the declared ordering and faults.

Keep definition, plan and run fingerprints separate. A non-specialized
risk parameter changes state or inputs and invalidates affected clocks,
while the compiled handler may survive. A payload layout, branch folded
under a premise, new effect, changed capability, numerical contract or
clock strategy invalidates every dependent artifact. Preserve evidence
for reused results. Never reuse an arm-specific arrival prediction
solely because another arm uses the same seed.

## Execution tables and cost

| Plan table | Per-run data | Work to pay for |
| --- | --- | --- |
| Family layouts, field maps and shared defaults | Typed columns for parameters, state, history references and membership generations | One program per compatible shape. One value per varying member. No cloned syntax, strings or route vectors per actor. |
| Dispatch templates and link maps | Due member selections, effective sparse links, pending envelopes and cancellation keys | Direct and paired mappings use arithmetic or indexed lookup. Share immutable broadcast payloads. Charge actual recipient work where delivery is observable. |
| Dependency index from read to affected clocks | Epochs, dirty selections, next deadlines and solver state | Touch only actual dependants. A common mark can genuinely invalidate an entire population. |
| Kernel and effect plans | Reusable per-worker scratch, staged effects and reservation sets | Batch compatible active lanes. Route disjoint work in parallel, combine by semantic arbitration. |
| Service and lifetime tables | Orders, contracts, holds, generations, unresolved obligations and archival cut | Recycle physical storage only after settlement, disclosure and evidence references are safe. |
| Measurement and evidence plan | Per-window accumulators, bounded history, durable segment references and reader cursors | Charge membership, outstanding work, retained lookback and archival throughput separately. |

Do not expand 100,000 actors into 100,000 copies of today's
`DispatchPlan` or flatten each account into a new kernel. A family must
also be able to run as singleton lanes for differential tests. Use
uniform parameters and contiguous spans for dense selections, indexed
sets for sparse work, and reusable storage for both. A lazy shared
observation can use a versioned source and visibility frontier only if
it preserves recipient permissions, absence, revisions, history demands
and all triggered effects. An actual broadcast handler can require O(N)
activations. No optimizer may erase them to meet a budget.

## Conditional arrivals

**M10.5b implementation.** [Edition 1](../../language/models.md#m10-occurrence-clocks)
defines the supported laws. The compiled schedule keeps one cursor per
independent clock or aligned family. An ordered set stores at most one
deadline per live cursor. Committing a new prediction removes the old
entry directly. The runtime stages only due and affected rows, checking
the reverse dependencies of changed state, balances and locks. It saves
the residual, anchor, rate, next tick and ordinal in the checkpoint and
rebuilds the index on restore. Queue IDs are assigned when an activation
is staged. Predictions do not appear in the pending delivery count.
Deterministic and shared triggers can fan out. Independent clocks keep
separate residuals even when their rates happen to agree. The common
business-time factorisation below remains a possible optimisation for
proven separable rates. See [measurements](../../benchmarks/clocks.md).

The [existing hazard](../../../crates/millrace-symbols/src/dynamics.rs)
and effects that change intensity are a starting point. Add a validated
coefficient plan with dependencies, validity intervals, units of inverse
economic time, and explicit integration and event-location rules. An
event opportunity is separate from the conditional mark and from a
successful order. Only legal, predictable information may drive the rate.

For an intensity-clock instance use the following reference algorithm.

1. Address a unit-exponential threshold by (replicate, owner generation,
   process, occurrence ordinal, threshold component). Track integrated
   hazard since the previous occurrence. Rates must be finite and
   nonnegative. Integrate the old rate up to the next discontinuity
   or crossing, whichever comes first.
2. At a rate change preserve the unused threshold. For example, with
   threshold 2 and rate 0.5 per second for two seconds the residual is
   1. A new rate of 2 gives the event at 2.5 seconds. A zero rate parks
   the clock without consuming its residual. Replace the old prediction directly
   or use generation checks with a bound on stale queue storage.
3. For an event at a discontinuity, the preceding path determines whether
   it is due. Its handler uses the ordinary frozen batch snapshot.
   Apply committed rate changes prospectively. Carry any integrated
   overshoot into the next interval. Advance the ordinal only on commit.
   A veto, checkpoint restore or unrelated draw cannot resample the clock.
4. Pin a tick frequency. In grid mode publish a located
   crossing at the earliest tick at or above its ideal time, including
   the exact tick on equality. This quantisation is an explicit numerical
   assumption. If one process has multiple occurrences within a tick,
   keep their marks and ordinals distinct at that tick, batch zero.
   Apply ordinary write conflicts and a bounded occurrence budget.
   Never hide overflow by dropping events or inventing an intra-tick
   economic ordering. Reject grids incompatible with the requested
   timing error. Exact discrete clock delays must remain integral.
5. Conditional samples use occurrence IDs and named component keys.
   A zero-sized order still consumes its opportunity. Keep the same
   primitive innovation for paired occurrences even if a policy maps
   it to a different size. Record unmatched occurrences. Endogenous
   events at different times need an explicit coupling correspondence.

**Shared dependencies.** With rates of the form a(i) × s(t), where a(i)
is fixed between individual edits and s is shared and nonnegative,
maintain a common integrated business clock. Order actors by their
next threshold in that clock's units. A change to s changes the inverse
mapping to economic time without redrawing or updating every threshold.
Adjust affected entries on individual a changes. Partition by identical
visibility and factor validity. Verify the factorization, numerical
error and replay class. The market program's equity threshold may break
the factorization. Fall back to explicit affected lanes when it does.

Thinning needs a proven dominating envelope and a specified failure
rule. Superposing independent point processes and choosing a member by
conditional weight can preserve a distribution while changing the
realised path or pairing. Admit it only under an appropriate declared
contract. An invalid bound fails before publication. No such transform
is the generic rule for dependent processes. Preserve the existing
[custom law and solver contract](../dynamics.md) for jumps, continuous
paths, history-dependent dynamics, replay and threshold detection.

## M10.5d service bindings

[Institutional services](../institutions.md) add typed terms to MarketIr.
Each Invoke use carries an endpoint and rank. The surrounding route
retains source, recipient, nominal event, payload and action site.
A written send supplies the occurrence and evaluated arguments. The
plan indexes managed venues. Active generations, outstanding principal,
remaining reservations and counters live in the run. A service can
reject a command without advancing a generation or serial.

## Recovery, evidence and conformance

M10.5c implements [settlement archiving](../trade-archive.md) at the
runtime commit boundary. Archive storage is a run selection independent
of the economic plan. It requires a plan with tracing disabled.

A restart binds the plan revision, topology and generations, current
calendar and process ordinals, residuals and numerical history, addressed
noise, active orders and obligations, pending deliveries, observation
frontiers, reducer state and durable evidence cut. Rebuild scratch and
physical indexes from verified state. Preserve stable IDs across a
layout change only with an explicit compatibility map. Version incompatible
artifacts and reject unverified interpretations. A failed storage commit
must leave a recoverable prior cut.

Require the same semantic inputs through text, Rust and generated
definitions. Compare identities by declared correspondence, amounts,
time, permission decisions, observations and first differing proposals.
Check byte-exact restart within each pinned deterministic plan. Publish
cold and incremental compilation time and peak memory, live bytes per
owner and active order, allocation traffic, dirty clocks, queue high-water
marks, effect arbitration, VM throughput, evidence bandwidth and restart
cost separately. Repeat with failed work, dormant actors, concurrent
replicates and slow readers. No preliminary speedup claim follows from
this design.
