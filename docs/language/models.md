# Models, events and time

[Edition 1](README.md) · [Examples](examples/events.mr) · [Study bindings](studies.md)

## M1. Model interfaces

A `model` declares a type of economic instance. A `mechanism` also admits
triggers and effects. A nested `model x: Q;` instantiates a model type Q
under a fresh identity x. Recursively instantiate its
children. State, observations, premise uses and drivers belong to the
instance. Sharing a type shares none of these. An activation is a demand
for a selection of named results or a delivery to a mechanism.

| Member | Rule |
| --- | --- |
| `in x: T;` | A required supplied value of T for this activation. |
| `param x: T;` | A configuration value fixed for this instance within a run. An optional constant default fills an otherwise unsupplied slot. |
| `obs x: T;` | Information actually available to this participant at the read instant. Require a permitted binding or delivery. |
| `state x: T = e;` | Owned persistent value initialized once per instance. Only the owner can declare its replacement equation. |
| `def x = e;` | An immutable directed definition. Infer the expression type or check the annotated type. |
| `out x: T = e;` | A distinct published result use. Check e against T and attach the output's own obligations. |
| `out x: T;` | Expose the local `def x` of exactly T. This pair shares a spelling but retains distinct definition and output IDs. Reject a missing definition, another provider or a second exposure. |

Place an output's contracts after its declared type. In the first form
they precede `= e`. In the second they precede `;`. In either form,
`result` in an `ensures` clause denotes this output's value.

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

### Projections and binding

A nested declaration may bind an `in` or `param` to `_`. This creates an
open port, even when the port has a default. A required observation can
never be a hole. An omitted argument still follows the ordinary binding
rules below. An open output cannot be read as a value.

`x(a)` selects expression a in the scope of x's published outputs and
visible module symbols. The call site supplies no local captures. Use
`self(x.a + y.b)` in a model to combine ordinary members in the enclosing
instance. A selection requires at least one unnamed expression.
`x(a, b)` preserves expression order and returns a pair. The dependency
graph includes the selected contracts, conditions and guards. An unused
sibling contributes no requirements to the selection.

A selection has type `model(inputs) -> T`. Its inputs are precisely the
open ports reached by the selected computations. Reaching the same port
twice contributes one input. Distinct reached ports with the same label
are ambiguous. Bind them separately or give the parent distinct named
ports. Inputs remain named and their declaration order is irrelevant.
See [T1](types.md#t1-type-identity).

`p.bind(x = e)` evaluates the supplied arguments and retains their values
in a new handle. At least one label is required. Each must be an unbound
input, appear once and have a compatible value. The original p is
unchanged. A selection of a fixed parameter fixes its argument for that
binding. A closed selection p admits `p.result`. It evaluates in the
current activation with the original instance identities, snapshot,
permissions and obligations. It cannot deliver an event, advance time or
create a fresh random site. Bare `result` in postconditions is unchanged.

A model may declare `sample shock: real = normal(mean = 0.0, deviation = 1.0) independent;`
with a visible sampler under [F6](functions.md). Its primitive inputs
belong to the instance. Inside one occurrence a repeated use, projection
or rebinding reads the same primitive coordinates. Changing the sampler's
explicit arguments can change its result. Separate independent instances
have distinct coordinates. A shared group couples matching named primitive
components. A sample is demanded lazily under the same guards as its use.
A failed sampler contract fails that activation.

### Interpreting a selection

`p via M` transforms a selection using an operation mapping
`mapping M: S -> T { ... }`. The result is a model handle. This form is
distinct from a column mapping. Require distinct source and target types. Transform occurrences of S in the open
inputs, output, tuples, sequences, nullable values and function signatures.
Preserve other types, including distinct units. A bound value of S enters
through the constant rule. Interpret a function body recursively unless
its resolved identity has an explicit handler. A named replacement of an
ordinary helper with explicit contracts is invalid. Handlers execute in their
own ordinary domain. They must implement any domain restrictions of a
replacement operation. There is no implicit fallback.

Each row names a source operation and an ordinary function. Match by
resolved identity, arity, transformed operand types in operand order and
transformed result. Minus with one operand means negation. `constant: f;`
requires f from S to T. `sample normal: g;` passes a selection-independent
coordinate identifier of type int, followed by the transformed explicit
sampler parameters in formal order. This replaces the sampler call before
any draw. An identifier denotes a coupled site in this graph revision.
It is neither the random value nor a portable seed.

Check every reachable operation in the selected graph. Preserve short
circuits, checks and branch order. A transformed branch condition must
still be Boolean. An unsupported operation, ambiguous handler, inaccessible
member or unresolved dependency is an error. A rejected handler contract
fails the computation. A mapping supplies an authored mathematical claim.
Typing alone establishes no equality of distributions. See the
[interpretation examples](../../examples/probability/README.md).

### Nested models and clocks

A model or mechanism can declare `model x: Q(a = e, b = f);`. The same
declaration is available in a handler body. Resolve Q as a visible model
in the declaring module. Resolve argument expressions at the instance site
and all internal names, types and defaults in Q's lexical environment.
Supply each required `in`, unsourced `obs` and non-defaulted `param` once
by name. Omit the parentheses for an empty argument list. Reject unknown
arguments, duplicate names, positional arguments and incompatible types.
A child cannot acquire an observation subscription or a resource grant.
Pass available information through the parent's permitted reads. Scenario
and study instances retain the separate binding form under [R1](studies.md).

Bind inputs as live expressions over the enclosing activation. A parameter
argument may use fixed parameters and constants. It cannot depend on a
sample, state, changing input or another instance's output. Only named
outputs cross the instance boundary. A child cannot capture an unbound
parent name. Select a child output with `x.y`. To expose it beyond that
scope declare an output in the enclosing model. Resolve definitions and
instances together, irrespective of source order. Reject recursive
containment and cycles of same-snapshot bindings, including self-bindings.

Each instance has a distinct path, even when two uses share a type. Within
one role all addressable model paths must be unique, including local uses
in distinct handlers. Each population member has its own persistent values.
A handler-local instance and its descendants exist only for that activation.
They may bind payloads, local definitions and samples to inputs. Reject
state, drivers and transitions anywhere in that local subtree.

Demand only the outputs needed by the activation and their dependencies.
Repeated reads in the same activation share the result. Enforce [F4](functions.md)
at the model boundary and on each selected output. An unused output's
contract does not force its evaluation. Reading an output cannot advance
a clock, resample an innovation or commit a change.

A persistent model may declare `next x = e;` for its own state x. At most
one equation may target each state. A handler's `advance child;` selects
all such equations in the named direct instance and its persistent
descendants. The enclosing mechanism supplies the clock through the
handler. The equations use the committed snapshot, including the old
values of all child states. Validate each proposal at its state type.
The equations and ordinary handler effects participate in the same M6
transaction. An omitted or inactive advance retains the old values.
A state without an equation retains its value. Reject a local, unknown or
transition-free target, duplicate advances in one body and conflicting
writes at commit. A model's own contracts concern the simultaneous
relationships on the selected snapshot. Mechanism postconditions apply
to the proposed post-state.

See [two forecasts sharing a clock](../../examples/dynamics/expectations.mr)
and [a decision local to checkout](../../examples/sundvik/households/household.mr).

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

A duration literal is a nonnegative integer in `nanoseconds`, `microseconds`,
`milliseconds`, `seconds`, `minutes`, `hours` or `days`. Accept the singular
spelling of every unit as well. One second contains 1,000,000,000 ns.
One minute contains 60 seconds, one hour contains 60 minutes and one day
contains exactly 24 elapsed hours. [Calendar days](calendar.md) use a civil date. Require an exact integral tick count on the selected grid.
An omitted link delay means zero. Add the delay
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
through nested fields or sequences. Construct them by field name, at the runtime boundary
or through typed library operations. Require exactly one valid value for
every field and the declared event identity. Projection preserves the
field type and the delivery's permissions.

`on p: E;` registers a trigger for deliveries of event type E on the
instance's route and binds p to that payload. This implicit form permits one
trigger. See [M8](#m8-handlers-and-links) for explicit handlers. Each distinct matching delivery creates one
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
from [std.finance](../../stdlib/std/finance.mr), subject to T3.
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

## M7. Singleton actors

An `actor` declaration defines an owner template. Inside a `scenario`,
`actor firm: Participant(...);` creates one owner. A `role` installs
a mechanism under that owner. The identity of an installation is its
scenario, owner and role path. Each installation gets private state.
Member names are unique in their containing scope. Resolve declarations
before uses, including forward references. Order in the file gives no
settlement priority. See [the payroll example](examples/owners.mr).

- Supply `in` and `param` by name, each once. Check expressions against
  the declared type, including dimension and currency. Only a parameter
  with a default may be omitted in a closed selection. Evaluate explicit
  arguments in the enclosing scope and defaults in the defining scope.
  Actor inputs are fixed at creation. Constants, definitions and contracts
  follow the model rules. Reject cycles and live reads in creation
  expressions. Evaluate entry and exit obligations during creation.
- A `res` declaration requests a resource under the enclosing owner.
  The singleton account provider is `std.finance.Account` version 1.
  Import `Account` from `std.finance`. In a resource initializer,
  `account(opening = expression)` requires an `Account<C>` target and
  an exact, nonnegative `Money<C>` opening representable in minor units.
  A user function cannot implement the issuance descriptor. A role
  argument may name a local resource directly to bind an opaque handle.
  Only an input may bind `posted(resource)` or `available(resource)`.
  Both read the owner's committed balance on demand. Available cash
  excludes locks. Neither includes provisional postings.
  An input of type `Shares<A>` may bind `inventory(resource)` to read
  the owner's committed title for the unique position in A at that
  account. `principal(resource)` requires `Money<C>` and reads the
  outstanding principal of the unique credit desk on that account.
  Require a local account, matching currency for money, and a single
  compatible provider. These calls use ordinary argument syntax.
- Select a pinned grant for each requested resource by owner and resource
  name. Require exact agreement on unit and opening, unique serials in
  the selected scope and validity at creation in the half-open interval
  [from, until). Reject missing or surplus grants. Validate the entire
  initial ledger before publishing any account. An opening in source is
  a request, never evidence of authority. Holding a handle does not
  grant debit or read rights. Recheck authority at use under M4.
- `on name: Event;` declares a receiving endpoint. `out event name: Event;`
  declares a sending endpoint and alone schedules no work. Resolve the
  event to its nominal declaration. Equal field layouts cannot substitute
  for event identity. A named external delivery selects one receiving
  endpoint by owner, role and port, supplies the qualified event and
  binds every field once by name. Resolve account fields by resource path.
  Check field types, grant validity and time before admission. Processing
  uses the same M3–M6 transition as an existing dynamic route.

A closed singleton selection contains named owners, links and starts.
Use flat event fields representable at the scalar boundary, fixed
arguments, account handles and live account inputs. The [payroll
manifest](../../examples/dynamics/owners.json) supplies both external
deliveries and provider pins. The [turns manifest](../../examples/dynamics/turns.json)
uses a source start and supplies only provider pins and run settings.
Keep numeric actor and route lists empty and omit numeric binding
tables. Mixing independently authored layouts is an error.

## M8. Handlers and links

See [the circulating cash loop](examples/turns.mr). Each explicit
`on p: E { ... }` defines a distinct receiving endpoint on an installed
role. Multiple endpoints may share an event type. A delivery activates
only its destination handler. All handlers of a role share the same
state. Reject mixing explicit handlers with the M3 implicit form or
ungrouped effects. Scheduled activations keep their separate scope.

- A handler may declare F4 obligations before its body. The payload
  is in scope in those obligations and the body. Mechanism-wide contracts
  must hold on every activation and cannot refer to a particular payload.
  Capture contract guards on entry. Check postconditions against the
  proposed post-state and the original payload. A failed obligation
  aborts the entire batch.
- A body declares local `def` values, model instances, samples and proposals. Require at least one
  effect, directly or inside a guarded body. Resolve definitions together
  regardless of order. Reject cycles, duplicate bindings and shadowing of
  visible members and endpoints. Local definitions stay inside the
  declaring body and its nested bodies. A mechanism-level definition or
  output may bind `posted(wallet)` or `available(wallet)` directly for a
  fixed local account handle. Check access on demand under M7.
- `when (condition) { ... }` requires a Boolean. Check the entire body
  statically. A false condition skips all demands within it, including
  nested conditions. All true siblings apply to the same entry snapshot.
  Reject duplicate `next` targets within one body. If active proposals
  conflict across bodies or deliveries, fail the batch even for equal
  values. No source ordering resolves the conflict.
- `send port = e;` requires an `out event` or `out command` of the exact nominal type
  of e. Evaluate e once per active site. Each named link carries one
  immutable delivery. A used output must be connected in a closed
  scenario, including a use under a guard. A declaration alone can
  remain unconnected. Sends and state updates are independent of
  transfer acceptance. Publish them together under M6.
- `link name: owner.role.output -> owner.role.input delay 12 hours;`
  connects an output to an inbox or an unsourced event observation.
  Require matching nominal event and field types. A link name identifies
  one connection. Parallel links create distinct deliveries. Permit
  one incoming link per observation. Observations follow M2 and never
  trigger the recipient. Omitted or zero delay delivers at the same tick
  in the next batch. A positive duration delivers at batch zero of the
  future tick. Convert the duration exactly, rejecting
  overflow. Preserve the occurrence tick. M6 bounds same-tick feedback.
- `start owner.role.input = Event { field = value };` supplies one envelope
  at the configured start tick, batch zero. Supply all fields by name
  exactly once. Use fixed creation expressions for scalars and
  `owner.resource` paths for accounts. Validate the nominal destination,
  grants and fields before admission. A start may seed an observation.
  Reject duplicate starts, an external delivery at the same initial
  endpoint and batch, or any collision of delivery IDs. Derive a start's
  external ID from the low 62 bits of the first eight SHA-256 digest
  bytes of the UTF-8 destination path read little-endian. Reordering
  declarations preserves the ID. A handle conveyed by any delivery
  grants no new rights.

## M9. Fixed populations

`pop workers: Worker(limit = 4) count 12;` declares a family of distinct
owners. Use a dimensionless, nonnegative, run-fixed integer for the count.
It must fit u32. The current engine admits at most 1,000,000 population
members in a selection. Zero still checks the template, known law domains
and links. It creates no grants, state, draws or deliveries. Named actor
arguments broadcast. Each member has private role state and resources.
The [shift example](examples/population.mr) and [manifest](../../examples/dynamics/population.json)
exercise three forms of routing in one tick.

### Identity and selection

Within a family the default keys are the integers from zero up to the
count, excluding the count. Alternatively supply a roster in the job,
for example `"rosters": {"workers": [101, 73]}` inside `economy` for two
workers. Require exactly one distinct unsigned 64-bit key per member.
Reject unknown families. Canonicalize in ascending order. Keys define
identity across matching scenarios. Numeric execution slots are local
to a plan. The initial generation is fixed for the entire run.

The owner, inbox, grant and start identities for a member derive from
the corresponding singleton identity and member key. Hash the bytes
of `millrace.member.v1`, one tag byte (0 owner, 1 inbox, 2 grant, 3 start),
then two little-endian u64 words for the singleton ID and key. Read the
first eight SHA-256 digest bytes as little-endian u64. For starts retain
the low 62 bits. A family link uses its participating member key, even
for fan-in. Reject collisions in each identity space.

A provider issues one grant per member from one pinned resource path
and serial. Use `opening` for an exact uniform opening. For a family the
provider may instead specify `max_opening`, a per-member ceiling in minor
units. Reject any negative opening or amount above that ceiling. Reject
both fields together, missing authority and unused issuance requests.
A zero-sized family requires no grant. No member obtains another's
authority through the family or by receiving a handle.

### Creation samples

A `sample` inside an actor binds a typed value once at creation. Its
arguments may depend on other creation values including samples. Reject
cycles. Declaration order does not determine evaluation order. Resolve
a visible function by [F6](functions.md#f6-innovation-bindings) first.
Only when the name is unresolved use the following built-in laws, whose
arguments must each be supplied once by name.

| Law | Result and rule |
| --- | --- |
| `Bernoulli(probability = p)` | Boolean true when U < p |
| `Pick(low = a, high = b, probability = p)` | Boolean or numeric alternatives of the declared type. Return b when U < p and a otherwise |
| `UniformInt(low = a, high = b)` | Dimensionless int, uniform over the inclusive interval. Require a ≤ b and use unbiased integer sampling |

For the first two laws p is a finite real in [0, 1] and U is an open
unit draw. Validate fixed arguments during scenario analysis. Check
dependent arguments before publishing the run. A failed initialization
creates no partial economy.

Use `independent` for a separate innovation at each named site and
member. Use `shared demand` to share a primitive in this creation cohort
across instances of the same actor template. Bernoulli and Pick may
share U. UniformInt requires a separate group and uses the same addressed
integer stream with each site's bounds. Applying different transforms
can give different results for the same shared innovation. An actor
sample can feed a role parameter or a resource opening. Per-occurrence
sampling is outside this creation rule.

Use the pinned stochastic stream with namespace 3 for independent and
4 for shared creation. Define H(a,b) as the first eight SHA-256 bytes
of UTF-8 a, one zero byte and UTF-8 b, read little-endian. Independent
scope and site are H(qualified actor type, owner name) and H("site",
sample name), with member key as occurrence (zero for a singleton).
Shared scope and site are H(qualified actor type, "") and H("group",
group name), with occurrence zero. Purpose is zero. Use the existing
open primitive for U and domain 5 for inclusive integers. Changing
the realisation requires selecting the economy again.

For an F6 function replace the site key for each innovation by the
first eight SHA-256 bytes of the little-endian eight-byte site key
followed by the UTF-8 parameter name, read little-endian. Keep the scope,
namespace, purpose and occurrence. Share inputs by component as in F6.
Apply each function with its own arguments before admitting the member.

### Routing and evidence

- A scalar information output broadcasts to each member. A family
  output can target a scalar handler, delivering one independent message
  per actual send. Each same-family link pairs equal keys. Reject a link
  between distinct families even if the counts and keys match. A passive
  observation cannot resolve simultaneous senders, so family fan-in
  requires a handler.
- `out command assign: Shift;` restricts each send to one handler.
  Reject broadcast, observation targets, multiple links and multiple
  send sites for that command in one handler, including guarded sites.
  Ordinary `out event` retains information fan-out. Neither form changes
  a ledger permission. Apply M6 conflict and rollback rules to the full batch.
- A family `start` targets every member once. An external delivery to a
  family must specify one `member` key, while a scalar delivery omits it.
  Resource fields may refer to a singleton or the receiving member's
  own family. Reject ambiguous family handles and unknown keys.
- Numeric history selection in the job addresses a route template and
  retains each member's deliveries separately. Public run queries use
  physical slots. Export joins use the [actor key and identity](../design/datasets.md).
  The pinned digest includes canonical domains, initial columns and
  targeted ingress. Reordering an imported roster permits exact restore.

## M10. Occurrence clocks

An installed mechanism may activate without a message. The
[arrivals example](examples/arrivals.mr) combines a timer, conditional
arrivals, local samples and a delayed report. All such handlers use the
same M6 transition, M8 scope, contracts and proposal rules as inboxes.
Every occurrence is one activation in batch zero, even when its guard
suppresses all economic effects. An occurrence grants no additional
information or authority.

### Elapsed and civil triggers

- `every P after A { ... }` fires at start + A + nP for each integer
  n ≥ 0, up to and including the run horizon. Require P > 0. The default
  A is P. Use `after 0 seconds` to include the starting instant.
  Elapsed periods have constant length through civil clock changes.
- `at HH:MM { ... }` follows M3. The named scenario default is UTC
  on every day of 86,400 seconds. A supplied civil table replaces the
  default. Each unique date gives its local midnight as an epoch second
  before offset adjustment and the possible UTC offsets in seconds at
  the requested minute. Compute midnight + 60 × minute-of-day − offset.
  The caller pins dates, including leap days, and zone rules in that table.
  No host time zone participates.
- One offset selects the only instant. For two distinct offsets,
  `Earlier` selects the larger offset, `Later` the smaller. For a gap
  there are no offsets. `Skip` omits either anomaly. `Reject` fails on
  either, and neither fold choice can resolve a gap. Reject more than two
  offsets, offsets outside (−86400, 86400), duplicate dates or duplicate
  resolved instants. Discard resolved instants before start. Sort by tick.
- Repeating the same timer declaration creates distinct activation
  sites. Ties share the frozen snapshot and the usual conflict rules.

### Processes and rates

Declare `process p: Law(...) independent;` or use `shared group` for a
common threshold stream within an installed role family. Require exactly
one `on x from p { ... }` in that mechanism. The process is private.
Only the occurrence body can use the law's mark fields. The unmarked
laws supply a trigger with no fields. Arguments are named and unique.

| Law | Contract |
| --- | --- |
| `Replay()` | Consume a pinned nondecreasing list of absolute grid ticks at or after start. Preserve duplicate entries. Require `independent`. Each member receives the list. |
| `Intensity(rate = r)` | Draw successive independent unit exponential thresholds in integrated hazard. |
| `CompoundPoisson(rate = r, high_probability = p)` | Use the intensity clock. At each jump bind `x.high` to a Bernoulli mark with probability p on entry. The body determines the jump's economic effect. |
| `Renewal(rate = r)` | Pin a named versioned adapter per installation. Map the unit exponential innovation and zero-based ordinal deterministically to a finite strictly positive integrated interval. Missing, mismatched or ambiguous implementations fail. |

`per_second(x)` takes a dimensionless real and constructs a real of
dimension inverse time in seconds. A rate must have this type and be
finite and nonnegative. It is piecewise constant between commits.
The transitive inputs of its definition, including both branches of a
conditional, may read fixed inputs, parameters, local state and authorised
posted or available balances or inventory. A shared population clock requires uniform
fixed inputs. Reject direct dependence on new random draws, payloads,
unavailable or continuously varying inputs. To react to news, commit
the observed change to local state in the receiving handler. An `at`
block can likewise change a time-of-day factor.

Start each clock with its first threshold. Integrate the previous rate
up to a discontinuity. Subtract that accumulated hazard from the residual,
then apply the new rate prospectively. A zero rate parks the clock with
its residual intact. For example, threshold 2 at 0.5/s for two seconds
leaves 1. A change to 2/s then produces an opportunity at 2.5 seconds.

Publish at the first grid tick that reaches the threshold, including
equality. Keep overshoot, add the next threshold and repeat while the
residual is nonpositive. Publish every such occurrence at that tick in
batch zero with a distinct ordinal. Do not invent a serial ordering.
An event exactly at a rate change uses the old trajectory and the
pre-batch snapshot. Recompute affected rates against proposed state and
ledger entries before accepting the batch. Numerical failures, excessive
bursts, conflicts and vetoes publish no part of the batch. A retry or
restore at the same cut preserves pending deliveries and innovations.

### Occurrence samples and replay

Use the M9 signatures for `sample` in a handler. Resolve local samples
and definitions by dependency, including references in distribution
arguments. Each active sample site binds once per occurrence. A false
`when` suppresses the entire nested demand. Require distinct sample names
within a handler, including nested blocks. An independent site uses
the recipient identity, site name and causal occurrence. A shared site
uses its group name and a common occurrence instead. Require a periodic,
civil or shared process occasion for shared marks. Grouped and scalar
execution must reproduce the same ordered envelopes, values and decisions.

For an unguarded primitive sample, reject literal probabilities outside
[0, 1] and reversed literal integer bounds during checking. The same
probability rule applies to a compound Poisson mark. Check a dependent
argument when its value is available. Preserve the guard on a nested
sample so an inactive branch cannot fail a draw.

Use the pinned M9 stream in namespaces 5 and 6 for independent and shared
marks, respectively. Scope is the physical recipient identity or zero for
a shared mark. The key is the low little-endian 64 bits of SHA-256 over
the UTF-8 sample or group name. For an F6 function use H(sample or group
name, innovation parameter name) from M9 for each component instead.
The purpose is zero. Use namespaces 7 and
8 for independent and shared thresholds, with scope zero, the physical
route identity or the same hash of the qualified group, and the process
ordinal. The occurrence key for a clock is domain 8 of the runtime
occurrence function over template route identity and ordinal. Neither
heap position nor worker order participates.

### Named run configuration

The optional `economy.clocks` object accepts these fields. Reject unknown
fields and unmatched pins. Times fit the run's inclusive grid domain
[0, 2⁶²]. Pin process names as `owner.role.process`, civil timers as
`owner.role.HH:MM` and elapsed timers as `owner.role.every_P_after_A`
using resolved tick counts. Suffix repeated timers with `#2`, `#3`, etc.

| Field | Value and default |
| --- | --- |
| `civil` | Map to `{ "dates": [{ "midnight": 1709164800, "offsets": [3600] }], "resolution": "Reject" }`. Omission uses daily UTC. |
| `replay` | Map to tick lists. Required for each replay site. |
| `adapters` | Map to `{ "name": "fixed", "version": 1 }` with nonempty name and positive version. Supply the corresponding Rust `RenewalLaw` to both `Run::with_adapters` and `Run::restore_with_adapters`. |
| `stop_before` | Map to exclusive cutoff ticks at or after start. No cutoff by default. Already emitted messages remain due. |
| `burst_limit` | Positive maximum occurrences per member per clock tick, default 4096. Exceeding it fails the batch. |
| `max_error_ns` | Optional upper bound on grid spacing for hazard clocks. Reject a coarser grid. This bounds location quantisation only. |
| `scalar` | Default false. True forces separate cursors for comparison. |

## M11. Institutional commands

For a named selection, bind a command link to its provider in
[`economy.services`](../design/economies/selection.md). Resolve
per-member positions and tickets by the sending member. An inventory
commit invalidates dependent conditional rates on that member.

An external mechanism binding may supply a `requests` map from each
outgoing command port to one pair of numeric route index and delay in
ticks. Require an exact nominal event match, a sender equal to the bound
actor, and a single service consumer. Evaluate the constructor and guard
as for any send. Validate the [endpoint contract](../design/institutions.md#request-contract)
on shared IR and recheck the presented generation and economic eligibility
at delivery. See the [production source](../../examples/dynamics/production.mr)
and its [deployment](../../examples/dynamics/production.json). The syntax
uses existing event, command, handler and send productions.

A [mixed deployment](../../examples/sundvik/README.md) can contain both
populations and fixed credit or workshop agreements. The deployed lender,
borrower, producer and standing worker must each name a singleton.
A population with one member retains population identity. Managed
orders from a population still use the sending member's own mandate.

[Simulation experiments](deployments.md) bind services to these command links
and can record aggregate measurements over a calendar year.

## M12. Periodic recording

An `expt` containing a `record p every duration;` request is a periodic
experiment. Require exactly one `using` of an economy scenario and one
or more such requests. Reject other items, duplicate paths and a mix of
periodic and ordinary requests. All durations must be equal after unit
conversion, positive and exactly representable in 1 through 2^62 ticks
of the selected run. The job must select the same scenario.

```millrace
expt Workday
{
    using Shifts;

    record workers.schedule.planned every 24 hours;
    record workers.clock.worked every 24 hours;
}
```

Resolve the first component in the scenario's owner or population scope.
A two-component path selects the posted balance of an account resource.
A three-component path selects a role's discrete state or an output
defined directly by the finance provider's `posted` on a bound account.
Preserve the resolved type, including currency or asset. Reject handles,
arbitrary computations and continuous coordinates. The experiment owner
may inspect these projections. The request creates no new actor read.
A population yields a row per member with its stable key. Never coerce
a family to a scalar or infer a sum.

Start the first interval at the run origin. Each interval spans the
declared number of ticks. Sample after all batches at its last tick and
before the next interval. Preserve a stock across an idle interval.
Report only fully covered intervals. Leave a partial suffix open.
Sampling may neither activate a mechanism nor split a numerical step.
See the [complete program](examples/population.mr) and the
[shared selection rules](../design/series.md) for additional manifest
requests, observation vintages, interval flows and distribution semantics.
