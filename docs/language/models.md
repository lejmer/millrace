# Models, events and time

[Edition 1](README.md) · [Examples](examples/events.mr) · [Study bindings](studies.md)

## M1. Model interfaces

A `model` declares a type of economic instance. A `mechanism` also admits
triggers and effects. Each `model x: Q;` instantiates one model or
mechanism type Q under a fresh identity x. Recursively instantiate its
children. State, observations, premise uses and drivers belong to the
instance. Sharing a type shares none of these. An activation is a demand
for a selection of named results or a delivery to a mechanism.

| Member | Rule |
| --- | --- |
| `in x: T;` | A required supplied value of T for this activation. |
| `param x: T;` | A configuration value fixed for this instance within a run. An optional constant default fills an otherwise unsupplied slot. |
| `obs x: T;` | Information actually available to this participant at the read instant. Require a permitted binding or delivery. |
| `state x: T = e;` | Owned persistent value initialized once per instance. Only the owning mechanism can propose a replacement. |
| `def x = e;` | An immutable directed definition. Infer the expression type or check the annotated type. |
| `out x: T = e;` | A distinct published result use. Check e against T and attach the output's own obligations. |
| `out x: T;` | Expose the local `def x` of exactly T. This pair shares a spelling but retains distinct definition and output IDs. Reject a missing definition, another provider or a second exposure. |

Inside the instance the shared spelling denotes the definition. Outside
it denotes the contracted result. A reference to a long-form output,
including an internal reference, selects that result with its obligations.
An internal definition never becomes an implicit export. To expose a
port or state use a long-form output with a different name. A pure demand
for a mechanism's output does not fire its handlers.

An instance also admits local constants, premises and drivers under
[L3](source.md#l3-scopes-and-kinds), [F3](functions.md#f3-premise-declarations)
and M5. Initializers can read constants, bound parameters and other
acyclic initial values of the same owner. Evaluate them after binding and
before the first instant. No activation, draw, delivery or transition
can run inside an initializer. A model without transition effects retains
its initialized state across activations.

## M2. Composition and information

For each selected port resolve exactly one effective producer using
[R1](studies.md#r1-background-and-binding). A run can supply a typed
input column, observation history or a link from an accessible output
to an input. Record the producer, destination, type, instance mapping,
permissions and time mapping. Link types must agree. Validate the entire
selected layout, including potentially demanded inputs. Reject missing,
duplicate, inaccessible or incompatible sources. An unavailable required
delivery fails on read. Absence never implies zero or the last value of
a different series.

Same-snapshot links introduce directed dependencies. Reject an
instantaneous dependency cycle even under a conditional. Read a committed
state or earlier delivery to express feedback. A simultaneous equation
system must use an explicitly named operation with a declared unknown
vector, residuals, solution selection, domain, tolerance and failure
policy. The external operation is pure and must reject failure to satisfy
its declared acceptance rule. A cyclic group of `def` declarations never
invokes a solver.

`obs x: T from p delay n minutes;` selects the authorised output stream
p or the named source mechanism's routed occurrence stream of type T.
Resolve a mechanism type to one source instance and one route in the
manifest. Reject ambiguity. An observation conveys only the selected
payload. Pin source identity, revision, occurrence, delivery, recipient
and permission. No read can reveal a pending, future or unauthorised
value. A later correction is another delivery and retains its origin.

Durations are nonnegative integral multiples of one, 60 or 3600 seconds
for `seconds`, `minutes` and `hours`. Omission means zero. Add the delay
to the occurrence time exactly. A new zero-delay delivery goes to the
next batch at the same time. A positive delay goes to the first batch
at its due time. Reject unrepresentable times. On a read use the latest
visible delivery by logical delivery instant, breaking ties by the route's
declared total precedence. Competing deliveries without such a rule fail.
An initial value, if needed, is a prior authorised delivery on that route.
Observation access, research access and authority to intervene are
separate permissions.

## M3. Events and activation

An `event` declares a nominal immutable record. Each field name occurs
once. Payloads consist of values from V1 excluding callables, including
through nested fields or sequences. Construct them at the runtime boundary
or through typed library operations. Require exactly one valid value for
every field and the declared event identity. Projection preserves the
field type and the delivery's permissions.

`on p: E;` registers a trigger for deliveries of event type E on the
instance's route and binds p to that payload. Edition 1 permits at most
one `on` per mechanism. Each distinct matching delivery creates one
activation. A route must name its recipient, trigger, payload type and
logical instant. Reject duplicate delivery IDs. Distinct deliveries of
equal data remain distinct. All ungrouped effects of the mechanism
belong to this trigger and require it. A trigger may have zero effects.

Each `at HH:MM { ... }` creates a separate scheduled activation at second
zero of the named minute on every active calendar date within the run's
inclusive horizon. The clock mapping fixes the calendar, epoch, zone,
active dates and the resolution of repeated or skipped local times.
An ambiguous, missing or off-grid mapping without an explicit resolution
is invalid. The default batch at an external instant is zero. A schedule
may designate a later batch explicitly. Duplicate blocks remain separate
activations. No effect is implicitly sequenced after another.

A nested T1 record in a payload retains its own nominal identity and
invariants. A record with the same fields as an event is never itself
a delivery. A payload binding is in scope only for its trigger. A definition or
premise depending on that binding inherits this restriction transitively.
Reject any demand outside the matching activation, including one through
a scheduled check or an unconditional contract. Validate mechanism
contracts on every activation. A pure output demand has no payload.

## M4. Proposals and settlement

| Effect | Proposal |
| --- | --- |
| `next x = e;` | Replace the owner's state x with e of the declared type. Evaluate e on the pre-batch snapshot. |
| `check p;` | Demand an accessible Boolean output or definition. Record its value and instant. False is an observed outcome. Use a contract to require truth. |
| `transfer(from = a, to = b, amount = x);` | Request one debit from a and equal credit to b. |

A posting must supply each of `from`, `to` and `amount` exactly once in
any order. Reject all other labels. Evaluate arguments in written order.
Accounts must be distinct live `Account<C>` values of the same currency
from [std.finance](examples/finance.mr), subject to T3.
The amount must be `Money<C>` in its exact default domain, positive and
an integral number of minor units. Check authority, applicable constraints
and ledger revision before settlement. An invalid proposal fails the
batch. A valid request can be refused under the chosen institutional rule.

Settle against the pre-batch ledger. The manifest identifies spending
limits, obligations, reserves, any credit facilities, refusal rules and
the priority or joint allocation policy for competing requests. If no
additional policy is specified, spending is limited to opening available
funds, insufficient requests are refused in full, and unresolved competing
claims on insufficient funds are a conflict. Never select winners by
declaration order. A priority rule reserves debits in its declared total
order. A joint policy must specify a unique allocation or report failure.
No incoming credit funds another request in the same batch unless an
explicit joint clearing policy authorises netting.

Record each accepted amount, refusal and reason. A refused transfer
changes neither balance and does not cancel other valid proposals.
A `next` in the same handler is unconditional on acceptance. Use a later
routed settlement notice for a conditional response. Reconcile all
accepted postings per currency, enforce resource bounds and reject
unbalanced ledgers, duplicated consumption or unmet mandatory guarantees.
Two proposed replacements of the same state in one batch conflict even
if equal. Reject statically certain conflicts at compilation. Detect
other conflicts before commit. Unwritten state persists.

## M5. Drivers

`driver x: Law(args);` names a runtime-supplied random variable. Resolve
Law in the driver catalogue, check arguments as in F1 and restrict them
to constants and instance parameters. The signature defines the read type.
A law specifies support, parameters, sampling algorithm and version.
The run additionally fixes the joint law, stream keys, seed or recorded
realisation and coupling across instances and study arms. Require explicit
independence or a declared dependence construction for distinct drivers.
A common distribution alone supplies no coupling.

The predefined `UniformOpen(lower, upper)` accepts two positional real
scalars with `lower < upper`. Draw a uniform integer k from 1 through
`2^53 - 1` inclusive. Return the nearest-even binary64 rounding of the exact
value `lower + (upper - lower) * k / 2^53`. Reject a parameterization if
either extreme k rounds to an endpoint. This defines a discrete open
uniform approximation. Its support contains no endpoint. The pinned
generator must sample k without modulo bias.

A read denotes the same draw for the same driver, instance, run
realisation and activation key, independent of evaluation count, branch
visits, vector width or worker order. A shared activation of several
outputs uses one key. No read creates an independent draw. An unneeded
draw cannot advance another stream. Retry, rollback and solver refinement
preserve the underlying realisation. A path law must specify consistent
interval subdivision and replay. A rejected trial cannot become a new
random experiment.

## M6. Logical transition

Order logical instants `(t, k)` lexicographically by canonical economic
time and nonnegative batch index. Distinct instants never compare equal
by tolerance. Use this reference transition for the clock, queued work,
instance state, ledger, deliveries and driver history.

1. Choose the earliest due instant, including any earlier activation
   located by a registered continuous mechanism. A solver trial is
   provisional. Pin its event-location, tie and error rules.
2. Freeze the previously committed snapshot. Make already scheduled
   deliveries due at this instant available to their recipients. Select
   all due activations together. Check applicable preconditions.
3. Evaluate their demanded values, output contracts and proposals on this
   common snapshot. Order independent failures by stable activation ID
   and [L5](source.md#l5-order-and-faults). No proposal is visible here.
4. Resolve proposals under M4, compute the simultaneous proposed state
   and check mechanism postconditions against it. Recompute any needed
   post-state definitions with the same activation and draws. Never fire
   effects during a check.
5. On success atomically publish the new state, results, notices, newly
   queued work, replay data and one increased commit sequence. On failure
   publish none, consume no deliveries and preserve the last checkpoint.
   Record the failure separately.

A run ends after all work through its horizon, including same-time
consequences, or at a reported failure. Pin a finite same-time batch
limit. Exceeding it is a failure, never permission to discard events.
Pause and resume only at committed boundaries. Replaying a checkpoint
restores the queue, bindings, topology, clocks, history, solver and driver
state as well as economic values. Implementations may partition or
parallelise work only while preserving this transition and evidence.
