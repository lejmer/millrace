# M10.5 language rules for sustained simulation

[Design](README.md) · [EBNF overlay](syntax.ebnf) · [IR](ir.md) · [Library contracts](library.md)

This is the M10.5 design target. The current [Edition 1 specification](../../language/README.md)
still governs the compiler. Existing rules apply except for the explicit
extensions below. The examples select the proposed library versions.

## 1. Vocabulary and compatibility

Replace the productions named `declaration`, `actor-type`, `actor-item`,
`template`, `coupling`, `event`, `scenario`, `background`,
`mechanism`, `mechanism-item`, `body`, `action`, `duration` and `request` in the published syntax with
their overlay definitions. Add the other productions. Keep the lexical
grammar and the reserved set unchanged.

| Construct | Meaning |
| --- | --- |
| `actor Client { ... }` | Reusable owner definition |
| `actor desk: Institution;` | One owner with a stable identity |
| `pop clients: Client count n;` | A family of distinct owners of one type |
| `res cash: Account<SEK> = account(opening = 50);` | Typed request for an owned resource at creation |
| `role maker: Dealer(position = book);` | Install a mechanism under this owner's authority |
| `link public: venue.book.tape -> clients.trade.tape delay 100 microseconds;` | Named, directed, typed connection |
| `start firm.pay.turn = Turn(...);` | Authorised initial delivery |
| `out event orders: Order<SEK, ABC>;` | Typed sending endpoint |
| `on order: Order<SEK, ABC> { ... }` | Receiving endpoint and handler with a local payload |
| `send orders = e;` | Propose an immutable message for the declared output |
| `every 5 minutes after 30 seconds { ... }` | Fixed elapsed period with an explicit first offset |
| `process arrivals: Intensity(rate = rate) independent;` | Declare a persistent stochastic event source |
| `on hit from arrivals { ... }` | Handle one occurrence, binding its mark to hit |
| `sample side: bool = bernoulli(p = p) independent;` | Bind a draw from the imported sampler in this scope |
| `when (p) { ... }` | Demand this group of proposals only if p holds |
| `record firm.plan.balance every 24 hours;` | Research series of committed values |

New alphabetic terminals are contextual. For example, `actor` at a
declaration head introduces a type, while `in actor: int;` still declares
a port. Distinguish `on x: E;` from a handler by its terminator,
`on x from p` by `from`, and `out event name` from `out event: T`
by lookahead. Existing `when` in a contract header remains an obligation
guard. No new symbols, implicit assignments or string-based parser
dispatch. Use dedicated contextual token kinds and identifier fallback.
Template arguments use ordinary named arguments. Type arguments on a
template follow its path directly. Explicit generic calls in expressions
use `::` as before. Extend T4's first-order generic slots to events,
actors and mechanisms. Require all non-defaulted template arguments
at installation. Check nominal event identities after substitution.
An event constructor takes every field exactly once by name. Apply
T1 and F1 to its pure construction, then check delivery authority
separately. No implicit specialization from a link's destination.

## 2. Ownership, instances and initialization

An actor type groups ports, configuration, creation-time definitions,
premises, sample declarations, resources and named mechanism roles.
It has an identity and an authority boundary. A role is a mechanism
instance with private state, inputs, observations and endpoints. Several
roles can use the same resource. Installing the same role twice creates
two state histories. Reading another role's private state by path is
illegal. A pure model or function remains usable inside a mechanism.

Apply the existing declaration, visibility, import, alias, no-shadowing
and contract rules to actors. Actor definitions are module declarations.
Actor instances, populations, links and starts are scenario background,
also available inline in an experiment. A partial scenario can leave
requirements unsupplied. Require a closed selection before preparation.
Use ordinary study rules for static questions. A query or hypothesis
requiring dynamic proof must identify a supported proof domain or
return an open obligation. A finite path is never a universal proof.

Constructor arguments supply named `param` or `in` ports. Each is one
explicit binding under R1. A separate `bind`, link, intervention or
constructor argument cannot supply the same port twice. A parameter
can have a replaceable constant default. A run-fixed expression may
refer to an opaque resource identity once issued. A role input may
also bind an authorised live read of its owner, recomputed on demand.
Actor-level `obs` is a receiving endpoint for shared information.
Bind it explicitly to a role's `in` for live reads. An actor-level
creation expression cannot depend on a live read, observation or clock.
Keep dynamic definitions inside the role.

Resolve all names first. Evaluate counts and fixed parameters, reserve
owner identities, then evaluate the acyclic graph of creation samples,
resource requests, role arguments and local initializers. A provider
descriptor such as `account(opening = 10)` constructs a pure request.
Only the runtime can issue the handle, debit an opening source or
validate a grant. A resource declaration is the only consumer of such a
descriptor. Use exact units and reconcile initial stocks and liabilities
before publication. Preallocate identities for mutual references, reject
dependencies on an unfinished value. A failed initialization publishes
no resources. Existing state initializers remain draw-free. Bind a
creation sample through a parameter to initialize heterogeneous state.

Resource paths in the scenario identify handles. A handle carries no
implicit permission to read a balance, observe future fills, trade or
debit the account. Check owner, provider, unit, validity, delegation and
use at the appropriate boundary. Roles sharing an account read the same
entry snapshot. Use declared reservation, priority or clearing policy
on contention. Ambiguous competing debits fail atomically. No role
order, worker order, link index or name supplies a priority.

## 3. Population and topology

`count` is a nonnegative, representable run-fixed integer. Zero gives
an empty family of a known type. Validate its definitions even when
empty. Initially assign semantic member keys 0 through n−1 under the
population identity. An imported roster can supply unique stable keys
instead. Preserve keys across layout changes and matched interventions.
Membership generations never recycle economic identities. A physical
slot may be reused after outstanding references have been redirected
or discharged. Creation on entry obeys section 2. Retirement revokes
new activity, while earlier obligations and authorised pending work
keep their original parties. An unbounded entry policy needs explicit
admission and storage limits. The first source slice has fixed counts.

A population path denotes a family of projections. A fixed parameter
binding, domain choice or intervention on such a path broadcasts its
value to all members. A creation sample is evaluated separately per
member under its coupling rule. A family cannot silently become a scalar.
A series on a family returns values keyed by member with effective
membership. A reduction needs a declared operator, units, missing-value
rule and population.

A `link` connects an output event to an input handler or an unsourced
`obs` of identical nominal payload type, including type arguments.
Its name identifies the connection, even for parallel links. The
identity of the authorising sender accompanies each occurrence.
A scalar source can broadcast information to a family. A family
can send to a scalar inbox. Within the same population, a family
link pairs equal keys. Reject unrelated family-to-family links without
an explicit joining mechanism. Never infer a Cartesian product.
Require exactly one destination for a command carrying a consumable
right, including an order or debit instruction. Check the right at
publication and consumption. Broadcasting a report creates no rights.

Each handler delivery is distinct. An `obs` stores the latest visible
value under M2 and requires explicit precedence if simultaneous values
compete. A link delay applies to availability. Protected reads retain
both occurrence and delivery instants. `start` supplies one checked
initial envelope per selected destination at (start, 0), with an
authorised source and stable external key in the resolved configuration.
One start per endpoint. Check ties with other ingress. A start to an
observation seeds its history. A start to a trigger activates it.
No hidden startup call or synthetic zero value.

## 4. Activation, effects and failures

A mechanism may expose multiple distinct block handlers. Each `on x: T`
declares a receiving endpoint x of event type T. The payload x is visible
only inside its body. `on x from p` consumes the occurrence type of an
owned process and binds x locally. Require a distinct handler per process
and unique endpoint names. For legacy `on x: T;`, preserve the M3
implicit handler for ungrouped effects and its payload scope. Never mix
that implicit form with explicit `on` blocks in one mechanism. Keep
existing independent `at` blocks and their payload restrictions.

Extend F4 with two contract subjects. Actor preconditions check fixed
arguments before creation. Actor postconditions check the proposed
initialized owner, including its creation samples and resources, once
before publication. A handler can place obligations between its trigger
and body. Its preconditions see that trigger's payload and visible
entry snapshot. Its postconditions see the same payload and the
proposed committed state. Neither subject introduces `result`.
Mechanism-wide contracts apply on every activation and can refer only
to values in scope for every applicable trigger. Use handler contracts
for payload-specific obligations. No contract may trigger a send or
acquire authority.

Bodies are declarative. Collect definitions and samples before binding
uses. Reject cycles and references escaping a conditional or handler.
A body must contain a reachable syntactic effect, possibly guarded.
A guard is Boolean. Type check both active and dormant code. A false
guard makes no proposal and demands no protected read or sample inside
it. Two true sibling guards both apply. Use ordinary pure `func` with
either body form for ordered algorithms, loops and temporary mutation.
A function cannot send, sample, transfer or schedule. A [uses clause](../../language/functions.md#f6-innovation-bindings)
describes which formal inputs the enclosing sample site supplies. The
function body sees only its argument values.

For each due activation freeze the existing M6 entry snapshot, including
newly visible observations. Evaluate demanded proposals, settle jointly,
check postconditions, then publish the whole batch. A `send` proposes
one occurrence per execution of its site. It does not synchronously call
the receiver. `next` and `send` in a transfer handler are independent of
acceptance. A response conditional on acceptance must use a later
receipt. Repeated deliveries producing conflicting writes to the same
state fail even when the values agree. Reject statically certain conflicts
early. The revisioned attempt, draws, clock cursors, queues, evidence and
accounting changes commit or roll back together.

## 5. Time and stochasticity

- Extend durations with `milliseconds`, `microseconds` and `nanoseconds`.
  Convert exactly to ticks using the plan frequency and checked integer
  arithmetic. Reject overflow or off-grid duration. A zero link delay
  delivers at the next batch, a positive delay at batch zero.
- For `every P after A` use start + A + kP for integers k ≥ 0. P must
  be positive. Omitted A means P. Explicit zero fires at start. Bound
  occurrence arithmetic and stop at the inclusive horizon. Do not shift
  the phase after suspension or skip due work on a long advance. Restore the
  committed ordinal and one next occurrence. An elapsed day is 24 hours.
- `at HH:MM` follows the actor's pinned civil calendar and its active
  dates, offset, fold and gap rules. A civil day need not last 24 hours.
  All handlers at one instant read the same pre-state. A close at that
  instant cannot retroactively suppress an arrival already due.
- A `sample` names a typed random variable, once at owner creation or
  once per demanded handler occurrence. Unlike a parameter-only driver,
  its law arguments may depend on the appropriate frozen snapshot and
  other acyclic samples. A shared record-valued sample can express a
  joint mark. Independent marginals cannot express arbitrary dependence.
- `independent` creates a distinct addressed innovation stream.
  `shared name` introduces or reuses a coupling group in the enclosing template,
  shared across its homologous instances for the same occurrence key.
  A qualified group names an existing accessible group. Share primitive
  innovations, applying each site's declared transform. Require compatible
  innovation dimensions, versions and an explicit common occasion
  (creation cohort, calendar occurrence or common causal event). Reject
  unaligned local arrivals. Broadcast a single event for a common public
  shock with heterogeneous delivery delays. Pair corresponding keys
  across arms under R4. Do not use global draw order.
- A `process` is persistent. Its catalogue entry fixes the occurrence
  type, permitted dependencies, time basis, law, integral or event rule,
  implementation version, checkpoint state, numerical policy and
  refinement contract. Separate observed values from innovations.
  A process can publish events from an intensity, jump, crossing,
  renewal, replay or custom law. No universal Brownian or Itô assumption.
  See [clock lowering](ir.md#conditional-arrivals) for the intensity case.

## 6. Observation and interpretation

Plain `record p;` retains R4. For `record p every P;` sample committed
values at the close of successive half-open intervals starting at the
run origin. For integral ticks the first close is start + P − 1 tick.
Include all batches at the closing tick. Emit only complete intervals,
report the uncovered suffix explicitly, never fill it with zeros.
Preserve observation permission, units, arm, visibility time, revisions,
actual dependencies and active assumptions. Stocks are last committed
values. Cumulative flows are cumulative at each close. Subtract adjacent
readings with the opening value to obtain period totals. No implicit
sum over snapshots. Sampling never activates a mechanism. A continuous
read requires a supported dense evaluation or a declared common solver
boundary across all comparable arms. Fail unsupported sampling.

Use the existing four outcomes. A mismatched currency or known invalid
period is a compile-time error. A realised negative rate, missing required
observation or unresolvable write conflict fails the logical attempt.
An unused subscribed feed can warrant a warning. A request to prove a
claim outside the solver's domain stays open. A valid refused order or
a false recorded check is evidence. A failed required condition is an
error. Report declaration and individual use sites in every frontend.
