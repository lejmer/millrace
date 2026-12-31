# Running a dynamic model

See [networks](network.md) for role bindings, linked deliveries, revision
journals and live substitution. Regenerate checkpoints before `MRDYN005`.

Follow the [CLI setup](../../examples/README.md#run-the-examples).
Use the [funding program](../../examples/dynamics/funding.mr) and its
[run manifest](../../examples/dynamics/funding.json) from the repository root.
The source describes what the participants compute. The manifest assigns
instances, authorities, clocks, streams, initial claims and policies for this run.

```sh
millrace check examples/dynamics/funding.mr
millrace simulate examples/dynamics/funding.mr --manifest examples/dynamics/funding.json --through 57720
cargo run --locked --release -p millrace --example dynamics
```

The check at 16:00 reads 10,000 öre in the fund's account. The sale settles
at 16:01. The privileged log shows the posting immediately, but the fund's
receipt counter stays zero until 16:02. The final balances in öre are
`[3000, 15000, 6000]`. Both claims have posted. The loan is still outstanding.
The count reported by the handler is its **entry** value. The state array
contains the committed replacement.

To suspend with a request pending, keep the same horizon and stop immediately
after the offer arrives. Use a fresh checkpoint filename.

```sh
millrace simulate examples/dynamics/funding.mr --manifest examples/dynamics/funding.json --through 57720 --pause-after 57540 0 --save offer.mrc
millrace simulate examples/dynamics/funding.mr --manifest examples/dynamics/funding.json --through 57720 --resume offer.mrc
```

With `--format json`, the [resumed report](cli.md#verify-checkpoint-replay)
must match the uninterrupted one, including the draw,
solver evidence and sequence numbers. To intervene, start a new run. In
`scenario.routes[0]` increase the send delay from 60 to 120 ticks. At the
deadline the fund now sees only 6,000 öre. Moving the calendar check from
batch 1 to 2 restores the original result. The Rust example varies both
controls and prints the three shortfalls.

## Authoring and inspection

- [ScenarioIr](../../crates/millrace-model-ir/src/dynamics.rs) and
  [ActionIr](../../crates/millrace-expression-ir/src/dynamics.rs) are the
  shared authoring format. The [Rust builder example](../../crates/millrace/examples/dynamics/scenario.rs)
  uses explicit slots. Each array assigns zero-based indices local to one
  pinned manifest. Preserve [semantic keys](hardening.md#m65a-stable-identities)
  and remap references when comparing repacked alternatives.
- `Workspace::simulation` accepts a [Job](../../crates/millrace-frontend/src/dynamics.rs).
  Emit a job with Serde JSON and keep it with the formatted source and imports.
  Each binding names a declaration and actor, optionally a trigger route,
  scheduled routes in block order, named parameters, inputs, observations and
  demanded outputs. Transfer policies follow the posting occurrences, with
  the trigger group first. Unspecified policies request ordinary payments.
  The unit table maps currency numbers to qualified source units.
- The binder builds typed routines for declarations, initializers, guard
  demands and effects. Each distinct declaration compiles once per job.
  Parameters precede state initialization. Initial state dependencies must
  be acyclic. A payload-dependent definition cannot escape the trigger.
  A scheduled handler receives no trigger payload. The VM memoises member
  demands within an activation. Postconditions use the proposed values,
  captured entry guards and the same random addresses.
- Event names in text bindings are qualified nominal identities. Runtime
  records flatten in declaration order. The boundary supports Boolean,
  integer, real, exact ratios, minor-unit money, shares, lot sizes, prices
  and live account slots. See the [market guide](markets.md) for the pinned
  account provider, order instructions and checkpoint version. Unconstrained
  nested records use those leaves. Other layouts, including variable-length
  sequences, require an additional boundary representation. The binder or
  manifest checker reports incompatible layouts. Pure M4 routines retain
  their own richer type support.
- `obs x: T from Producer` forwards a named instance's routed occurrence.
  `from Producer.output` forwards a selected scalar output. Use an instance
  name to distinguish multiple producers of the same type. The manifest
  must authorize the target route. An injected producer cannot bypass a
  declared delay. A prior authorized value may be delivered at startup.
  A source-free observation uses the bound route's delivery history.
- `compile_scenario` checks all declared effects and calls, including
  statically dormant effects. The lowered `DynamicPlan` exposes read-only
  tables, a revision digest and a refinement class. Compiler internals
  construct the tables. A Rust host can implement `Kernels` for additional
  pure operations with a pinned kernel revision. The backend receives
  individual authorized ports. Only the runtime can publish results.
- `Run::step` advances one accepted interval or one logical batch.
  `try_step` adds a pre-publication veto. `advance` drains the inclusive
  horizon. Inspect `trace`, `state`, `process`, `balances`, `posted`,
  `exposure`, `inbox` and `evidence` on a trusted host. An exposure lists
  debtor, creditor and outstanding principal in storage units. Access to
  the whole run or CLI report is privileged. M10 owns external sessions.
  Full retention is the default. [Required history](hardening.md#m65d-observation-and-replay)
  restricts `inbox` to archived routes. `retained_deliveries` gives a
  count even when the underlying history is private. `trace().iter()`
  expands records lazily. `Delivery.fields` is a compact `Payload`.

## Time, information and settlement

One economic second is an integral number of ticks fixed by the plan. The
range ends at tick 2^63 − 1. Logical time orders tick then batch. A delay of
zero uses the next batch. A positive delay uses batch zero of the new tick.
Calendar dates supply the epoch second of local midnight before offset
correction and the possible UTC offsets in seconds **at the requested
minute**. Choose earlier, later, skip or reject for non-unique readings.
For a gap only skip or rejection is valid. Calendar occurrences use the
civil date within a route. External IDs occupy the low 62 bits. Calendar
and generated deliveries have separate ID ranges.

A delivery identifies its route, occurrence, data revision, occurrence
tick and logical release. A correction is another delivery. The runtime
retains the original. The visible set includes surviving due deliveries.
A validity of n ticks covers ages zero through n−1. Hold reads the latest
visible entry. Sample requires the current logical instant. Accumulate
sums deliveries in a window with both endpoints explicit. Empty reads
are missing. Presence and absence are separate Boolean reads. Use explicit
precedence when simultaneous entries compete for latest. Larger precedence
wins. Unordered independent occurrences can still activate separately.

Unconditional cancellation names a pending ID and requires the source's
authority. The manifest rejects a simultaneous tie by default or chooses
cancel-first or execute-first. Cancellation of cancellation in one batch
fails. All handlers read one opening snapshot. Two writes to the same
state fail. The accounting transaction validates units, positive amounts,
delegation, capacity, claim direction, loan or settlement identity and
one-time consumption. Under scarcity the smallest explicit priority
reserves funds first. Insufficient opening funds are the sole refusal
reason. Missing or tied competing priorities fail the batch. Incoming
funds are available in a later batch. An optional notice carries the
acceptance flag and requested amount. All operations, notices and history
commit together. A failed batch restores the due set. The committed
continuous prefix remains available for retries.

The batch limit bounds same-tick feedback. The work limit bounds transitions
per advance. A solver failure, ambiguous arrival or exhausted budget
preserves the last commit. Diagnostics use MR-D001 during construction
and MR-D002 during execution, with time, sequence and delivery context
when available. Both catalogues render the same structured reasons.

## Processes and stochastic contract

Use the [process tests](../../crates/millrace/tests/processes.rs) as
executable Rust examples. A process specifies owner, initial value, law,
integral interpretation, method, optional driver, maximum step in ticks,
absolute local tolerance and optional barrier. Rates use seconds. Solver
trials read one common vector per linked component. Only a synchronized
prefix can commit. See [integration groups](hardening.md#m65f-integration-groups).

| Evolution | Method and interpretation | Numerical contract |
| --- | --- | --- |
| Constant rate | Linear, pathwise | Evaluate from the last rate or jump anchor to avoid split drift |
| Coupled affine system | Adaptive Heun, pathwise | Common Euler predictor and trapezoidal corrector, halve on excessive local difference |
| Additive or geometric diffusion | Euler–Maruyama for Itô or stochastic Heun for Stratonovich | Additive steps use Brownian increments directly. Compare geometric steps to their analytic endpoint on the same increment |
| Compound Poisson or gamma subordinator | Increments, pathwise | Fixed marks or infinite-activity positive increments, with conditional bridges |
| Lévy triplet | Increments, pathwise | Drift, Gaussian coefficient, signed independent jump bins and explicit small-jump treatment |
| Integrated intensity | Integrated hazard, pathwise | Carry accumulated hazard across rate changes. A fixed or unit-exponential spacing defines each threshold |
| User-defined evolution | Versioned custom method and declared integral | A pure trial receives the retained history if requested, addressed noise, grid, tolerance and endpoints. Return a proposed value and local error |

An incompatible law or method fails before time advances. A custom
implementation supplies a unique matching interpretation and must support
refinement. Its version identifies its behavior and any fixed external
data. It can implement a delay equation, rough driver or other evolution
without a Markov or semimartingale assumption. A trial has no mutable
scheduler handle. Custom code is trusted to honor its purity and error
contract. An error exceeding tolerance at one tick fails the transition.

For the triplet use the truncation function x for absolute sizes at most
one and zero otherwise. A bin of mark x and mass λ contributes x times
its Poisson count, less xλh for compensated bins on an interval of length h.
Stable bin keys address independent streams. A positive cutoff declares a
measure approximation. Supply the residual second moment per second and
choose omission or an independent Gaussian with that variance rate. The
variance of the omitted compensated martingale is h times that moment.
Quadrature, cutoff and tail bias require separate model-specific checks.
The gamma law samples an infinite-activity process without this cutoff.
There is no general exact sampler for an arbitrary supplied Lévy measure.

A monotone linear or hazard crossing uses a bracketed search for the first
representable tick, honoring direction, equality, initial activation and
rearming. Coincident hits enter the queue together. A jump across an armed
barrier schedules a later batch. Changing a rate creates a new anchor.
Hazard renewal keeps overshoot and uses the next addressed spacing. If a
second arrival falls inside the same tick, refine the clock or accept an
ordering diagnostic. Other barriers use **every tick**. The report marks
grid monitoring. It cannot certify the absence of a between-tick excursion.

### Draws and refinement

Version 1 uses the locked ChaCha12 and distribution implementations.
SHA-256 derives the generator seed from the domain tag, seed, replicate,
coupling group, namespace, driver scope or shared scope, key, operation domain,
occurrence, purpose and optional component. Integer words use little-endian
encoding. Rejection sampling consumes only that address's local stream.
The event purpose is the data revision. Generated occurrences derive from
parent occurrence and revision, source and destination route identities
and the action key. A barrier uses its process key and crossing ordinal.
Queue position and actor storage order are independent of shock identity.

UniformOpen samples integers 1 through 2^53−1 without modulo bias. It
rejects rounded endpoints and uses exact rational interpolation for general
bounds. Other laws include normal, exponential, Poisson, gamma and recorded
scalar values. A referenced unresolved driver blocks compilation. An
unreferenced unresolved declaration has no effect. Equal laws alone use
distinct streams. Shared scope explicitly aligns draws. Gaussian loadings
mix a shared standard normal with independent residuals, including bridge
innovations. Equal loadings a and b on a common factor give correlation ab.

Intervals use canonical dyadic roots starting at 0, 1, 2, 4 and subsequent
powers of two. At a midpoint the conditional Brownian half has mean half
the parent and variance one quarter of the duration. Split Poisson counts
binomially and gamma mass with a beta fraction. Obtain the right child by
subtraction. Overlapping requests reuse those same addressed innovations.
Summation order can change low bits. Count roots too large for exact binary64 integer
coordinates split into aligned independent dyadic roots before sampling.
The split depends only on intensity, clock rate and absolute position.
A single-tick mean, draw or sum beyond the consecutive integer range
fails. For large means outside the original sampler domain, use Hörmann
transformed rejection with centered proposals and stable log probabilities.

### Replay and experiments

The versioned checkpoint contains the plan digest, realisation, pending
generated deliveries, ID cursor, history, state, ledger, process anchors,
guard state, custom history, trace and solver counters. A run borrows the
ordered input and calendar schedule from its pinned plan. At each step
merge its due prefix with generated deliveries in ID order, then stage
clock emissions. Advance the shared input slice only on commit. Restore it
by binary search past the last committed batch, including when a continuous
prefix reached the next input tick but has not processed it yet. This
costs constant space per path beyond the active batch. When a route can
cancel a scheduled input by ID, retain the indexed mutable queue and
include those pending messages in the cut as well. The checksum detects corruption.
Use trusted files, the same source, bindings, locked dependencies, law versions
and arithmetic target. The reader validates the body against the actual
checkpoint length before reconstruction.
Recovery checks the supplied plan and reconstructs transient indexes. A
checkpoint does not evaluate a trial. Choosing an extra horizon inside an
interval explicitly changes the numerical partition.

`compare` streams a baseline, a paired or independent intervention and a
refinement through one observation function. It uses online moments and
retains no population of trajectories. The refinement must match the
economic digest and can only tighten step or tolerance. Report the sample
mean and its Monte Carlo standard error, the mean arm difference and its
standard error, and the root mean square difference under refinement.
This last number measures sensitivity to the selected discretization.
Neither it nor a local error estimate bounds the total model error.

See the [benchmark](../benchmarks/m5.md).

See [dynamic plan hardening](hardening.md) for identity and replay requirements.

### Observed prefixes and continuation

For an absolute process level use `EffectIr::Observe { process, value,
through }` on the publication route. The value comes from a real field.
The process declaration supplies the initial level before the first
delivery. Use one unconditional observation action per observed coordinate,
with at least one initial delivery. A level assignment can cross a guard.
It appears as `observed` in the flows table. A jump still adds a delta.

Hold the committed level between deliveries up to the inclusive tick
`through`. Other active coordinates can read this level throughout.
Integrate to that tick, commit deliveries at that tick under normal batch
ordering, then evolve from the resulting level. A delivery after the
handoff or an intervening simulated jump or rate write before it fails.
The ordinary simultaneous-write rule applies at handoff. A hold through
the requested horizon gives historical replay. The declared law, driver,
integral and method determine continuation. A time split consumes no
random draws for a held coordinate. Custom history includes actual
publications and subsequently accepted evolution steps. It does not grow
with elapsed dormant ticks. On restart the plan supplies the same boundary
and the checkpoint supplies the current level, driver identity and history.

The host must choose which published series reacts to an intervention.
A pinned exogenous stream remains fixed across paths. A paired difference
conditional on that path cannot establish how the publisher would respond.

## Operational clocks

Bind a process in scenario IR with an optional `clock` field. For example
the following field makes its driver consume 256 ticks per unit of the
absolute activity level of process 1.

```json
"clock": { "process": 1, "ticks_per_unit": 256, "quantization": "Exact" }
```

The same field in Rust is `Some(TimeChange { process: 1, ticks_per_unit:
256, quantization: Quantization::Exact })`. Omit it for physical time.
The plan checks actor ownership and joins both processes into a single
integration group. The source must have a nonnegative initial coordinate.
A linear rate, nonnegative drift with nonnegative Poisson jumps, gamma
subordinator or refinable custom law supplies the coordinate. Custom
proposals must be adapted and monotone. The engine can check decreases
and finiteness at proposed endpoints. Causality inside a host callback
is the provider's obligation. Nested time changes and external jumps or
absolute resets to a clock source are rejected. Use the clock's increment
law for discontinuities. A rate change committed by an event at tick t
affects the next physical interval. Negative rates fail before commit.

For a proposed physical interval [a,b], propose all source levels first,
including the levels of sources declared after their consumers. Convert
both absolute endpoints to operational ticks using the exact product of
the binary64 level and the positive integer frequency. Require values
in [0, 2^63 − 1]. `Exact` rejects a fractional product. `Floor` explicitly
discards its fractional part. For instance the binary64 value nearest
0.3 times ten is just under three before rounding, so its floor is two.
An author needing exact decimal tenths can instead supply integer counts.

Apply the declared diffusion, compound Poisson, gamma or Lévy solver
over the resulting interval, including drift and jump compensation.
Equal endpoints carry the previous value without a draw. A discontinuity
consumes the entire operational interval at its physical endpoint. Guards
sample the accepted physical grid. They cannot see intermediate excursions
inside a clock jump. A failed trial publishes neither endpoint. Refinement
uses the same addressed path at the new absolute boundaries. Repeating
a step schedule from a checkpoint reproduces the original values.
Changing the step schedule can change numerical error, including the
effect of a near-boundary quantization. Reuse a driver, shared stream or
Gaussian factor only with the same clock, frequency and quantization.
The physical scheduler still orders all deliveries and settlement.
See [evolution.rs](../../crates/millrace/tests/processes/evolution.rs).
