# The executable economic graph

[Framework axioms](axioms.md) · [Executable network contracts and limits](network.md)

What changes when a buyer settles a trade? Two cash balances change, a claim
is discharged and a notification may be sent. A recipient can copy the
notification without settling the trade a second time. An agent may learn of the
payment well after the money becomes available.

Millrace represents this distinction with **mechanisms that own state, typed
ports that expose interactions, and links that route values**. The mechanism
responsible for settlement validates and commits the transfer. Drawing another
link to a report cannot move money.

This document defines the semantics a Rust implementation and an external
client must agree on. It leaves storage layout, numerical methods, stochastic
laws and the wire format open.

Model IR owns the economic structure. Equations and guards reference
Expression IR, and premises have identities in Assumption IR. Keep
control flow within one calculation distinct from the economic dependency
graph across mechanisms and time. A delayed feedback edge can be legal
even when an instantaneous expression cycle would be rejected. See
[semantic validation](architecture.md#semantic-validation).

## 1. Structure at an instant

A graph snapshot at logical instant $\tau$ is a directed multigraph with ports.

$$
G_\tau=(V,P,E,o,s,d,\Gamma,\pi,B).
$$

| Symbol | Meaning |
| --- | --- |
| $V$ | Active mechanism instances, each with a stable identity |
| $P$ | Disjoint sets of input ports $P^-$ and output ports $P^+$ |
| $E$ | Active directed links, each with its own identity |
| $o:P\to V$ | Owner of a port |
| $s:E\to P^+$ and $d:E\to P^-$ | Source and destination ports |
| $\Gamma$ | Declarations for mechanisms, ports and links, including references to assumptions |
| $\pi$ | Acyclic containment hierarchy rooted at the economy |
| $B$ | Bindings between exposed subsystem ports and their internal endpoints |

Identifiers survive renames, layout changes and regrouping. Retiring an object
closes its interval of validity $[\tau_\mathrm{start},\tau_\mathrm{end})$.
A later object cannot inherit its ID. A single mechanism definition may have
many instances with different state, parameters and connections.

An economic entity can span several mechanisms. A fund might own an account,
a decision policy and an observation history. Each refers to the same fund ID.
Ownership of a state variable means authority to update it. Legal ownership
of the asset it describes is a separate economic relationship.

### Port contracts

Each port declares a direction, value domain, unit and economic identity,
delivery semantics, multiplicity and access policy. A link connects an output
to a compatible input. Parallel links are distinct even if their endpoints
coincide.

| Delivery | Meaning | Example |
| --- | --- | --- |
| Signal | A value at an instant, with an explicit sampling or validity rule | Cash available in a particular account |
| Event | A distinct occurrence with an ID, occurrence time and delivery time | A settlement notice |
| Request | A proposed action addressed to an authorised mechanism | Settle claim C7 |

A request can fail. The authorised mechanism publishes its outcome as an
event. Observing a request gives no authority to commit it.

A required scalar input has one producer. Optional inputs declare absence
semantics. Multiple producers require a declared collection or reduction rule,
including tie handling when order matters. Fan-out copies a value or delivers
the same identified event to subscribers. Splitting a payment requires an
explicit allocation mechanism.

Conversions, aggregation, delays and conditional disclosure belong to named
mechanisms, which may be stateless. A simple link preserves the payload.
For example, converting lots into shares requires an instrument-specific lot
size. Converting a quoted price into a cash obligation also requires quantity
and the applicable contract terms.

### From the exploratory network to a model

| Concept in the network | Possible executable representation |
| --- | --- |
| Tick size | Output of a versioned tick schedule indexed by instrument, price band and session |
| Maturity date | Contract parameter read by a calendar mechanism that emits a maturity event |
| Trading session | Calendar and venue state producing a phase signal and transition events |
| Holdings | State owned by a position ledger, exposed through separately permissioned views |
| Projected shortfall | Derived output of a calculation over eligible resources and obligations |
| Weather shock | Output of one shared driver consumed by several production mechanisms |

The mapping is many-to-many. A diagram label such as *affects* records a
candidate dependency. To execute it, specify the producer, consumer, payload,
timing, permissions and the consumer's response.

### Which ports can influence each other?

A link runs from an output to an input. To continue a path through a
mechanism, specify which inputs can affect which outputs. Write $P_v^-$
and $P_v^+$ for the ports owned by $v$ and declare two relations.

$$
R_v^0,\ R_v^+\ \subseteq P_v^- \times P_v^+ .
$$

A pair in $R_v^0$ permits influence in the same batch. A pair in $R_v^+$
permits influence via a later batch or future state. A pair can belong to
both. Include dependencies through control flow, such as a limit that
determines whether an order is accepted. Mark conservative approximations
when the exact relation is unknown.

A structural path alternates external links with these internal dependencies.
It expresses possible influence. Timing, permissions and guards can prevent
a particular traversal. An instantaneous path uses only $R_v^0$ internally.
A dependency that crosses a topology revision must follow the actual events
and state versions across that revision.

## 2. Mechanisms and evolution

For mechanism $v$, let $X_v$ be its state space, $U_v$ and $Y_v$ its input
and output spaces, and $\theta_v$ its resolved parameters. A stateless
calculation has a singleton state space. A declaration gives the initial
state or its law, activation conditions, read dependencies per output, allowed
effects, invariants and assumption IDs.

At an activation, a mechanism proposes a transition.

$$
(\hat x_v,y_v,r_v)
=F_v(\tau,x_v^-,u_v,\xi_v;\theta_v).
$$

Here $x_v^-$ is the state before the activation, $\hat x_v$ the proposed
successor, $y_v$ the proposed outputs and $r_v$ the requested effects, such as
future events or topology changes. The engine publishes committed outputs
only after validation. A pure calculation can supply provisional values
inside a joint calculation without publishing them outside it.

$\xi_v$ is the permitted input from explicitly named random drivers.
Deterministic mechanisms need none. A stochastic mechanism may instead
declare a conditional law over its proposals. The model must then specify
how that law couples to other random mechanisms. Marginal laws alone do
not determine a joint simulation.

Between events a mechanism can declare continuous dynamics. For example,
a family of mechanisms can share a vector driver $W$.

$$
dX_v(t)=b_v(t,X_v,U_v;\theta_v)\,dt
       +\sigma_v(t,X_v,U_v;\theta_v)\,dW(t).
$$

This example uses the Itô convention. A model using it declares the driver
components, their joint law and the inputs available at each time. Continuous
state evolves to the next event or guard crossing. If a crossing occurs
earlier than a scheduled event, process the crossing first. Record numerical
approximations to crossing times.

A design may name an unresolved driver, transition law or policy. A run must
resolve every reachable placeholder or explicitly exclude that branch with a
checked condition. Never substitute zero noise or independence silently.

### State of a run

A graph by itself does not determine the future. A checkpoint also needs
the state of its mechanisms, pending events and messages, random driver state
and any solver history required for replay.

$$
S_\tau=\left(G_\tau,(x_v)_{v\in V_\tau},Q_\tau,D_\tau,H_\tau\right).
$$

The run manifest fixes the model revision, resolved assumptions, external
inputs, ordering and replay guarantees. A checkpoint refers to that manifest.
A graph snapshot for display may expose only a projection of $S_\tau$.

## 3. Time, information and feedback

Use logical instants $\tau=(t,k)$ ordered lexicographically. The first
coordinate is economic time. The second orders batches at the same time.
A model can use different calendars and local clocks if it defines their
mapping to this order. A replay sequence number identifies committed records
without introducing additional economic priority.

The [execution semantics](execution.md) specify how to find the next instant,
resolve competing effects and reproduce a run. Each batch follows these rules.

1. Advance continuous state to the next activation time and freeze the
   pre-batch state. Deliver observations due at this instant.
2. Resolve instantaneous dependencies and evaluate proposals against that
   snapshot. A dependency on a value written earlier at the same economic
   time must identify the earlier batch or use a joint calculation.
3. Resolve competing requests using the declared priority, allocation or
   clearing rule. Check the whole proposed update, including constraints
   involving multiple mechanisms. Two individually affordable withdrawals
   can jointly overdraw one account.
4. Commit the accepted changes atomically. Record outcomes, enqueue messages
   and apply validated topology changes for the next snapshot. An economic
   rejection may itself be an outcome. A failed invariant invalidates the
   proposed commit.

Retiring a mechanism requires a disposition for pending deliveries, live
claims and references to its ports. Never discard an obligation by removing
a node. Revalidate affected links and instantaneous dependencies after edits.

**Feedback.** Construct the instantaneous dependency graph from links and
each output's declared dependence on current inputs. A read of previously
committed state breaks an instantaneous cycle. Evaluate acyclic dependencies
in topological order. Each cyclic component, including a self-loop, needs a
declared joint rule, for example solving $z=F(z)$ with a specified choice
among multiple solutions and defined failure behaviour. Reject an unresolved
cycle. Also detect unbounded chains of batches at a fixed time and report
the triggering events. An implicit delay would change the economics.

**Information.** An observation $m$ has an occurrence instant $c(m)$ and a
recipient-specific availability instant $a_i(m)\ge c(m)$. For a recipient
$i$ with initial information $\mathcal I^i_0$, the available information is

$$
\mathcal F^i_\tau=
\sigma\left(\mathcal I^i_0,\{m:a_i(m)\le\tau\}\right).
$$

Include authorised private observations and realised private random draws
in this history. A decision at $\tau$ must be measurable with respect to
$\mathcal F^i_\tau$. Revisions append observations with their own availability
times. Apply this rule to research features as well as participant policies.
The debugger may inspect a wider view. Access checks cover derived outputs
and traces so a hidden balance cannot leak through a diagnostic.

## 4. Composition and resolution

For a subtree $C$ of leaf mechanisms, the boundary consists of all links
with exactly one endpoint inside it.

$$
\partial C=\{e\in E :
\mathbf{1}_C(o(s(e)))\ne\mathbf{1}_C(o(d(e)))\}.
$$

Expose each crossing through $B$ with its original link ID, port identities,
direction and contract. Repeated expansion must recover the same leaf
endpoints. A shared driver outside the subtree remains a shared input.
Internal storage and pending events stay with their owners.

A collapsed view must also preserve which inputs can reach which outputs.
For example, grouping two independent currency ledgers under one bank does
not create an exchange mechanism. A path entering the SEK ledger and leaving
the EUR ledger needs an actual internal dependency. Answer path queries on
the expanded graph or use a boundary reachability relation that distinguishes
instantaneous paths from paths requiring subsequent events.

**Changing the view** leaves the executable model untouched. **Replacing a
model** changes its implementation and records a new experiment. A replacement
must implement the same boundary contract. A live replacement additionally
requires a migration of state, outstanding obligations, queued messages and
driver references. Reject the switch if the migration cannot preserve them.

For a proposed coarse model $L$ and a detailed model $H$, declare a projection
$P$ of detailed output histories, a family of input scenarios and interventions
$\mathcal U$, a horizon $T$, a discrepancy measure $d$ and a tolerance
$\varepsilon$. One possible acceptance criterion is

$$
\sup_{u\in\mathcal U}
d\left(
  \mathcal L(P(Y^H_{[0,T]}(u))),
  \mathcal L(Y^L_{[0,T]}(u))
\right)\le\varepsilon.
$$

Specify compatible initial conditions and include joint observables when
shared risks matter. A finite experiment can estimate discrepancies for
tested cases. Report sampling uncertainty and the scenarios actually tested.
Passing a few trials cannot certify the bound over an untested input family.

## 5. Experiments, traceability and clients

Keep three related graphs distinct.

| Graph | Question | Contents |
| --- | --- | --- |
| Model | What could influence this output? | Declared ports, links, effects, assumptions and subsystem boundaries |
| Execution | What contributed to this value in this run? | Versioned reads, event deliveries, realised draws, solver results and commits |
| Presentation | What may this viewer inspect at this resolution? | Permitted projection with expandable groups and references to the underlying records |

A feedback loop in the model can unfold into ordered records in the execution
trace. Represent a simultaneous solution as one joint record with inputs and
outputs. The trace explains a computation. A necessity claim needs a separate
argument or intervention.

Use one catalogue for assumptions defined in data and named declarations in
code. Each model element references its applicable entries by ID. The run
records the effective values and the source of each override. A counterfactual
identifies the changed IDs, preserved inputs, recomputed outputs and how
drivers are coupled. Drawing an extra sample from one driver must not shift
unrelated streams in a paired comparison.

A language-neutral client needs stable model and instance IDs, typed port
and link declarations, containment and boundary bindings, the permitted
assumption catalogue and run records. A snapshot identifies its run, view,
schema version and sequence position. Subsequent changes identify their
predecessor in that view so the client can detect gaps and request a new
snapshot. Changing the view must never change execution order.

## 6. Worked example — settlement and a deadline

Use the payment scenario from the [axioms](axioms.md).
The [M2.2 example](../../crates/millrace/examples/settlement/scenario.rs)
declares the opening cash, C7, a settlement request and the contractual
deadline. The checker reads the fund's committed opening balance and
evaluates the shortfall through the VM. The ledger issues a notice only
when C7 is paid. Its declared route implements the fixed disclosure delay.

The buyer already owes the fund SEK 50. The fund owes a separate creditor
SEK 100. The following example stops at the deadline check, before any
outgoing payment. The initial buyer balance of SEK 80 is an additional
scenario input.

| ID | Declaration |
| --- | --- |
| `claim.C7` | Buyer owes fund SEK 50, initially unpaid |
| `cash.initial` | Buyer SEK 80, fund SEK 60 |
| `deadline.amount` | Fund must have SEK 100 available |
| `deadline.time` | 16:00 on the scenario day |
| `deadline.order` | Settlement precedes the check at equal economic time |
| `fund.resources` | Only settled cash is eligible, with no other inflows or credit |
| `notice.delivery` | The fund's policy learns settlement from a notice at 16:02 |

`C7` is one claim seen as a payable by the buyer and a receivable by the
fund. The ledger owns its status and both balances. The scheduler requests
settlement at a scenario-supplied time. The deadline checker reads the ledger directly under its
contractual authority. The fund's policy has a separate observation port.

| Source port | Payload | Destination port |
| --- | --- | --- |
| `schedule.settle` | Request identifying C7 | `ledger.settle` |
| `ledger.fund_cash` | Settled SEK balance | `check.available` |
| `contract.deadline` | Check event with amount due | `check.due` |
| `ledger.settled` | Identified settlement event | `disclosure.input` |
| `disclosure.delivered` | Notice available at 16:02 | `policy.inbox` |

The [scheduled check](execution.md#scheduled-checks-in-m25c) implements
the two incoming check ports. The same delivery triggers the calculation
and supplies the amount due. Its authorised reader observes the fund
balance before any same-batch postings. Only the privileged trace can
join those bindings to the payment and the numerical result.

Let $(b,f,q)$ denote buyer cash, fund cash and the outstanding claim in SEK.
A valid settlement of C7 requires $q=50$ and $b\ge q$. Its atomic update is

$$
(b,f,q)\longmapsto(b-q,f+q,0).
$$

This preserves $b+f$, $b-q$ and $f+q$ in this closed, fee-free transfer.
A repeated request for C7 cannot settle it again. The check computes
$g=\max(0,100-f)$ from the committed balance at its own instant.

| Settlement instant | Check instant | State read by check | Shortfall |
| --- | --- | --- | ---: |
| (15:59, 0) | (16:00, 1) | (30, 110, 0) | SEK 0 |
| (16:00, 0) | (16:00, 1) | (30, 110, 0) | SEK 0 |
| (16:01, 0) | (16:00, 1) | (80, 60, 50) | SEK 40 |

Intervene on `deadline.order` alone by checking at (16:00, 0) and settling
at (16:00, 1). The middle case now has a SEK 40 shortfall. In both versions
the notice arrives at 16:02. Moving only that notice cannot change this check
because the policy has no route back to the ledger in this model.

A shortfall follows from the ledger and the contract. Predicting a sale in
another market requires additional mechanisms for the fund's response,
instrument eligibility and execution. Record those assumptions and the
observable prediction separately before proposing an empirical test.

## 7. Minimum conformance checks

| Test | Required outcome | Axioms |
| --- | --- | --- |
| Collapse and expand a subsystem with parallel links and independent ledgers | Recover the original port pairs and link IDs without adding a cross-currency path | A01, A02, A11 |
| Supply a second execution price for a trade already priced by matching | Reject conflicting producers | A02, A03 |
| Submit C7 twice or submit two jointly unaffordable payments | Preserve the ledger identities and apply the declared rejection or allocation rule | A04, A07 |
| Connect two consumers to one unresolved weather driver | Permit design inspection and block affected runs until the driver is resolved | A05, A09 |
| Delay only the notice, then reverse only the equal-time priority | A notice delay alone leaves the result unchanged. Reversing priority at 16:00 adds SEK 40 to the shortfall | A06, A07, A10 |
| Connect EUR cash directly to the SEK check | Reject the link and identify both ports | A08 |
| Replay from a checkpoint with the notice pending, with and without a GUI | Deliver the notice once per recipient and recover the same trace under exact replay | A12, A13 |
| Infer forced selling from the shortfall alone | Flag the missing response policy and observable test | A09, A14 |
