# Simulation execution semantics

**Design draft · v0.1** · [Axioms](axioms.md) · [Graph](graph.md) ·
[Expressions](expressions.md) · [Assumptions](assumptions.md)

At 16:00 a fund receives a payment and a creditor checks its balance. Which
balance counts? The contract determines the answer. Changing the number of
worker threads, inserting a solver trial or attaching a GUI must leave it
unchanged.

This document defines a reference execution for a fixed model, initial state,
external input history and realisation of the random drivers. An implementation
may use other algorithms if it meets the declared replay contract. The design
does not prescribe a Rust scheduler, solver library or transport.

[Execution lowering](architecture.md#two-lowering-stages) preserves the
guards and source identities of a validated selection. The runtime
evaluates dynamic conditions on the permitted snapshot. A compile-time
fact valid on one path cannot grant authority to evaluate another path,
draw a random value or publish a proposed effect.

The [M1 runtime](architecture.md#fund-activation-in-m1) implements one
part of these semantics. A caller supplies the active rows. The runtime
publishes all their decisions together or leaves the previous result
intact. Its sequence counts successful activations. M2.1 adds discrete
time and inbox selection. M2.2 adds atomic payments, withdrawal priority
and notices triggered by settlement.

## 1. Time and state

Use the graph's logical instant $\tau=(t,k)$, ordered lexicographically.
Economic time $t$ advances between physical instants. The nonnegative integer
$k$ orders batches at one physical instant. Increasing $k$ consumes no
economic time. All members of one batch share a pre-batch snapshot.

| Coordinate | Determines | Example |
| --- | --- | --- |
| Economic time | Elapsed duration and calendar position | Interest accrues from 15:59 to 16:00 |
| Batch index | Which effects at the same time are already visible | A check in batch 1 can read a settlement committed in batch 0 |
| Numerical step | Where a solver approximates a trajectory | An adaptive solver tries two half steps |
| Commit sequence | Checkpoint and replay position | A viewer resumes after record 812 |
| Wall time | How fast a run executes or displays | Pausing playback for a minute |

Declare a canonical time representation, resolution, epoch and clock mappings
in the manifest. Pin the calendar and time-zone rules. Define how ambiguous
local times, non-trading days and off-grid times are handled. Reject an
unrepresentable instant unless the model declares a conversion. Never compare
queue keys using a pairwise floating-point tolerance. Approximate equality can
produce inconsistent ordering.

The [graph checkpoint](graph.md) captures the state after a commit, including
its logical position and commit sequence. It includes the active topology, mechanism
states, pending events, driver state and solver history. The queue holds
**scheduled** work. Continuous evolution can reveal an earlier activation.

A scheduled event carries an immutable identity, due instant, source and
target IDs, payload, occurrence or originating decision reference, and the
rule that chose its timing. Distinguish an event from its deliveries. A
delivery has its own identity, recipient and availability instant. Copies
of the same delivery cannot apply its effects twice. Two equal-valued orders
with different identities remain two orders.

### Fixed external calendar

M2.1 represents a `LogicalInstant` as elapsed whole seconds from scenario
start (`u64`) and a batch index (`u64`). The C7 example starts at midnight
on one scenario day. All inputs are on this grid. Civil time conversion,
off-grid input and continuous triggers are outside this first scheduler.

An `OccurrenceId` identifies an external fact with a source, instant
and typed payload. A `DeliveryId` identifies one use of that fact, naming
an inbox and its availability instant. An `InboxId` names a recipient,
permitted sources, payload type and simultaneous delivery rule.
The supported payloads are claim references and integer minor currency
units. The compiler rejects unknown references, unauthorised sources,
payload or currency mismatches and delivery before occurrence. An external
fact can be available immediately. Events caused by a commit must wait
until a later logical instant.

| Policy | Rule within one inbox at one instant |
| --- | --- |
| `Single` | Allow at most one delivery. Reject competing deliveries at compilation. |
| `Collect` | Admit all deliveries. IDs provide stable presentation order only. |
| `FirstByRank` | Each delivery requires a distinct explicit rank. Admit the smallest rank. Retain all contenders in the privileged batch record. |

Only ranked inboxes accept ranks. These rules select observations.
A claim reference carries no posting authority. Simultaneous withdrawals
require a separate resource rule and a ledger check.

The [queue](../../crates/millrace-runtime/src/queue.rs) stages the least
available instant through an inclusive economic second. Repeated calls
after each commit drain every batch at the horizon before returning no
work. Staging exposes only the admitted messages for a requested address.
Dropping the attempt preserves queue position, sequence and committed
inboxes. Committing consumes the complete due set, including suppressed
contenders, and advances the queue sequence once. A prior commit at the
same economic second is visible when staging a later batch.

The host holds the privileged plan, queue and batch records. Supply
participants only with slices for their own addresses. The host can
read earlier deliveries through `EventQueue::inbox`. Its index is
bounded by the committed cursor. A lookup using another recipient's ID
with the same inbox returns no messages. A network client permission
system remains future work. The runtime supports [exact replay](restore.md).

### Atomic settlement

M2.2 implements a closed, single-currency ledger. A request identifies
a claim with a fixed payer, payee and positive amount in integer minor
units. Opening cash must be nonnegative. The recipient of the designated
collecting request inbox owns the ledger. Only authorised sources can
submit requests there. The owner and an optional reader per account can
read its committed balance. The host supplies the participant identity.

Bind cash with `OpeningBalances::bind` before starting a settlement run.
A binding borrows exactly one plan. Runs copy the amounts once and may
outlive the binding. Changing the opening can change which claims settle
and which notices are issued. The plan's calendar remains unchanged.

1. Freeze external deliveries, issued notices and draw requests due at the least
   instant. Every checker reads the opening state, even when a payment
   is due in this batch.
2. For each payer, consider distinct claims in increasing priority order.
   Simultaneous claims require explicit, distinct priorities. Reserve
   opening cash for each affordable payment in full. Skip unaffordable
   payments and continue. Incoming funds become spendable next batch.
3. Record one outcome per request. A refusal consumes its delivery and
   leaves the claim open for a later request. Copies of an open claim
   in one batch get one decision and duplicate outcomes for the rest.
   Delivery IDs order those copies for reporting. A previously paid claim
   always gives `AlreadySettled`.
4. Combine debits and credits by account with widened integer arithmetic.
   Check conservation and each final balance before publishing. A paid
   claim may reserve one notice for a dedicated collecting inbox. Its
   actual occurrence time is the settlement instant. Its declared delivery
   must be strictly later. External deliveries cannot populate that inbox.
5. Commit balances, claim status, consumption, newly issued notices and
   the batch record together. A posting error or dropped attempt leaves
   the prior publication and pending work intact. An unchanged invalid
   batch fails again on retry.

`SettlementRun` exposes the latest committed batch. Outcomes and claim
status are privileged. The exact-size iterator `SettlementBatch::outcomes()`
yields one value per request in payer, priority, claim and delivery order.
It reads the committed statuses and recovers identities from the matching
plan revision. Reading the trace never advances the ledger. A batch with
no requests publishes an empty trace. Give each recipient only its addressed
`SettlementInbox`. Iteration yields delivery values, in delivery ID order
for collecting ports, from the external calendar, issued notices or draw
requests. Even a partially read or forgotten attempt leaves the entire
batch available for retry. A new notice may arrive before an older
pending delivery. It cannot join its own issuing batch. The [C7 example](graph.md#6-worked-example--settlement-and-a-deadline)
uses separate routes for the checker and the policy.

### A numerical check in a settlement batch

For a host-driven root without an observation declaration,
`SettlementAttempt::stage_check` consumes the payment attempt and
evaluates one selection on a bound simulation. The host supplies the
checker inputs from permitted pre-state reads. The runtime does not
infer a binding from an account ID or verify the origin of host data.
A successful `CheckedSettlement` holds both attempts exclusively. Its
only publication operation commits both. Empty selections follow the
ordinary numerical activation rules. Numerical and settlement sequence
numbers each advance from their own last commit.

On a numerical error or an abandoned attempt, neither publication,
sequence, balance, claim nor queue cursor changes. Host edits to working
columns remain available for correction. The last committed decision
still reads its frozen input evidence. Retrying uses the same opening
cash until a settlement succeeds. A positive shortfall is a valid result
and does not by itself veto a payment.

### Scheduled checks in M2.5c

A [CheckIr](../../crates/millrace-model-ir/src/model.rs) belongs to one
output use. Its reader is both the recipient and the sole instance of
this activation. Every external delivery on the named single-valued
money inbox triggers one check at its availability instant, including
the batch number. An earlier occurrence or an unrelated message at
the same second cannot activate the check. The inbox must have one
authorised sender. The selected calendar must contain a matching use.
Multiple deadlines can reuse the same declaration.

Each reachable column input has exactly one source. The root, input
and column identities are distinct. Fixed values retain their own
bindings and cannot also receive observations.

| Source | Value at activation | Who can change the working column |
| --- | --- | --- |
| `PreBalance(account)` | Committed balance immediately before this batch | Runtime after checking owner or reader permission |
| `DeliveredMoney` | Minor units of the admitted trigger delivery | Runtime |
| `External` | Initial external value or most recent recorded edit | Host |
| `Intervention` | Initial experimental value or most recent recorded edit | Host |

The two derived sources require exact integer money in the source
currency. A scalar with the same bits is invalid. The checker rejects
undeclared, unreachable, aliased or fixed destinations. Selecting a
scheduled root together with another root is unsupported. An independent
selection of an ordinary root keeps its own input contract.

The [C7 definition](../../crates/millrace/examples/settlement/scenario.rs)
binds CASH to the fund account and AMOUNT to the delivered obligation.
At (16:00, 1) the checker sees SEK 60 even if a simultaneous approval
will raise cash to SEK 100. An earlier committed approval is visible.
The host supplies no placeholders for either input. It cannot change
those inputs by editing the run, editing an attempt or resuming a file.

Use a `ReplayContext` to run a selected check. A plain `SettlementRun`
executes only the ledger and calendar, without any numerical selection.
A scheduled numerical plan cannot start as a standalone simulation.
A recorded attempt's `commit()?` includes the required activation.
`commit_checked` accepts only row zero once at the trigger. Independent
activation and empty selections cannot substitute for the check.
Capacity failure precedes evaluation. Evaluation failure restores
working observations from the previous publication and leaves explicit
host edits in place. Retrying sees the same pre-state.

## 2. Selecting the next instant

Initialisation binds the model, resolves required declarations, validates
initial balances and ports, and schedules initial work. Evaluate guards that
can be active at the start under their declared initialisation rules.
Record the starting checkpoint before processing that work.

At one economic time, drain all due batches in increasing $k$ before
advancing the clock. Once none remains, the earliest known boundary is

$$
b=\min\{t_{\rm queue},t_{\rm calendar},t_{\rm input},T\}.
$$

Here $T$ is the inclusive experiment horizon. An absent source contributes
$+\infty$. Calendar and input boundaries include changes to the validity of
rules or externally supplied signals. The next scheduled event may be much
later than the next state-dependent activation.

Advance tentatively from $t$ towards $b$ using the declared continuous
dynamics and driver paths. Search for earlier guard hits and stochastic
arrivals. Let $h$ be the earliest detected activation under those numerical
rules. Accept the trajectory only up to $t'=\min(b,h)$. Gather **all**
coincident causes at $t'$ and give each its declared batch. A scheduled
boundary has no implicit priority over a crossing.

The following reference loop assumes a finite horizon. A boundary is marked
consumed once, even if it causes no discrete action.

```text
initialise at t0
repeat
    if a batch is due at the current economic time
        execute the least due batch atomically
        continue
    if the current time equals T
        finish with a checkpoint
    b = earliest known future boundary, capped at T
    segment, causes = advance and locate up to b
    validate the segment and its boundary causes
    commit the accepted prefix and schedule all new causes
```

An accepted prefix ends before discrete effects at its endpoint. The commit
records the new time, continuous state, solver and driver state, and newly
scheduled causes together. Preserve work already queued there. Internal
integration steps need no economic event. A purely discrete model can jump
directly to its next boundary.

All events at $T$, including their same-time consequences, run before the
final checkpoint. Preserve later obligations in the checkpoint. Ending a
run neither settles them nor cancels them. A display refresh or a request
to inspect a past instant must not insert an integration boundary. An implementation that accepts live inputs must
declare how it knows inputs are complete through the next boundary. A late
input requires explicit rejection or a recorded replay from an earlier
checkpoint. Wall-clock arrival cannot silently change completed history.

### Crossings and stochastic arrivals

A guard declares its predicate, crossing direction, treatment of equality,
initially active behaviour and rearming rule. A continuously monitored barrier
and a barrier checked only at a venue close are different contractual rules.
A jump can cross a barrier without touching it. Re-evaluate affected guards
after a jump and schedule resulting actions in a later batch unless they were
part of the same declared joint transition.

For continuous monitoring, specify the detection method, time precision and
failure policy. Endpoint signs alone can miss an excursion and return within
one step. In a diffusion, refining a time grid alone supplies no certificate
that a crossing was absent. Record any missed-crossing approximation. If
localisation cannot resolve which side of a deadline a hit lies on, refine
or apply an explicit boundary convention. Otherwise report an unresolved
ordering. A solver tolerance cannot silently amend a contract.

For a model using an integrated intensity clock, draw a named unit exponential
threshold $E$ and accumulate

$$
A(t)=\int_{t_0}^{t}\lambda(s)\,ds,
\qquad \lambda(s)\ge 0.
$$

The next arrival is the first time $A(t)\ge E$. If another event changes
the intensity first, preserve the accumulated hazard and threshold unless
the model explicitly resets that clock. A predicted arrival under the old
intensity becomes stale. After a coincident hit, the event's declared
transition rule governs renewal or cancellation.

For example, take $E=1.5$ and an initial intensity of 0.5 per minute. At
minute one the accumulated hazard is 0.5. If the intensity rises to 2 per
minute, the remaining unit of hazard takes half a minute. The arrival moves
from minute 3 to minute 1.5. There is only one arrival for this threshold.

## 3. Executing a batch

At $(t,k)$, the accepted continuous prefix and all earlier batches are
visible. Consider the due set frozen for this attempt.

1. **Prepare.** Stage deliveries due now in the authorised inboxes. Resolve
   guards, subscriptions and applicable assumptions against the snapshot.
   A participant can act on a delivery available now. It cannot inspect
   a different recipient's pending message.
2. **Evaluate.** Evaluate active expressions and instantaneous dependencies
   on immutable bindings. Compute proposed outputs, requests and state
   updates. No trial value is a committed observation.
3. **Resolve.** Apply the declared matching, priority, allocation or joint
   solution rule to competing effects. Recompute any provisional value
   dependent on an allocation that changed. Include mutually dependent
   allocations and outputs in the same joint problem.
4. **Validate.** Check resource limits, ledger identities, ownership, access,
   scheduling, topology and pending obligations on the complete candidate
   state. Validate the effects of rejections as well as acceptances.
5. **Commit.** Publish the accepted state and topology changes together with
   consumed delivery IDs, queue changes, driver positions, outcomes and
   trace references. Advance the commit sequence once. Only now may an
   observer receive the committed record.

A current input may supply another calculation in the same batch through
the graph's instantaneous relation $R_v^0$. A newly emitted event that
depends on this commit must be scheduled strictly after $(t,k)$. Zero
latency permits $(t,k+1)$. Scheduling into a closed batch is invalid.
Economic rules requiring the same snapshot must use a shared batch or joint
transition. Repeatedly scheduling zero-delay messages changes visibility.

Multiple effects on one state owner must be combined by its declared rule.
For instance, two incoming payments can be summed once per distinct claim.
Committing the last proposed account balance would silently lose a payment.

A cancellation names the original event. A cancellation committed earlier
can suppress a pending event. If cancellation and execution are due together,
the venue must explicitly arbitrate between them. The order in which the
queue returned the requests has no economic force.

A rejected order, failed payment or default can be a valid committed outcome.
A violated invariant, unsupported algebraic loop or failed numerical solve
cannot. Discard the failed attempt, retain the last committed checkpoint and
report the failing inputs and rule. A retry must reuse the corresponding
driver realisation. Diagnostic records of failed attempts cannot reach agent
inboxes.

Require progress in economic time or a terminating sequence of same-time
batches. Detect repeating zero-delay cycles when possible. A configured
batch limit also bounds nonrepeating chains. On exhaustion, stop with the
triggering chain and last committed state. Never add a fictitious delay to
make the loop terminate.

## 4. Simultaneous equations and competing requests

Construct the instantaneous dependency graph over the affected ports and
effects. Include control dependencies. Process its strongly connected
components in dependency order. Acyclic calculations evaluate directly.
A cyclic component, including a self-loop, needs a declared joint rule.

For a residual $F(z,u)=0$, declare the unknowns, fixed inputs, domains,
selection among multiple solutions, stopping criteria and acceptance tests.
Normalise residuals with compatible units. A small residual alone does not
establish admissibility, uniqueness or branch identity. Validate the selected
solution against the original constraints. Numerical initial guesses, solver
budgets and fallback choices belong in the manifest.

**Example.** In an illustrative clearing rule, price $p$ is measured in SEK
per share and quantity $q$ in shares. The coefficients below use those units.

$$
p=100-\tfrac12 q,\qquad q=2(p-94),\qquad q\ge0.
$$

Substitution gives $q=12-q$, so $q=6$ and $p=97$. Repeated direct substitution
starting at zero alternates between 0 and 12 shares. Publishing an iterate
would make the trade depend on the iteration budget. Commit the validated
pair together. If the selected solver cannot find one, report failure.
No intermediate price is a market print. The [bounded joint solver and auction](markets.md#joint-clearing)
implement this example in integral price and quantity units.

**Resource conflict.** Two simultaneous withdrawals of SEK 70 and SEK 50
each pass an isolated balance check on SEK 100. Together they exceed it.
Under an all-or-nothing policy with the SEK 70 request explicitly ranked
first, the first succeeds, the second is rejected and SEK 30 remains.
Without a declared conflict rule, report the ambiguity. Stable IDs may
order diagnostics. Using them for allocation requires an explicit model rule.

## 5. Stochastic drivers and retries

Define the random inputs of an experiment independently of worker scheduling.
Identify each driver by its model ID, instance or shared scope, replicate
and coupling group. Identify a discrete draw by the semantic occurrence and
purpose. Identify a path query by the driver, coordinates and interval under
its refinement scheme. Specify the generator, version, root seed or recorded
innovations, mapping to draws and any joint law.

- Two consumers of the same realised shock see the same value.
- Solver iterations within one activation hold the relevant noise fixed.
  An additional trial or a rejected proposal cannot shift an unrelated stream.
- A refined interval must be consistent with previously exposed driver
  values. A rejected long step must not replace the path with an independent
  one selected by the rejection criterion.
- A recorded path or precomputed future draw remains inaccessible to an
  agent until its authorised availability instant.

### Splitting a Brownian increment

For a standard scalar Brownian driver over a fixed interval of length $h$,
suppose a trial has already sampled the total increment $D$. To split at a
fixed fraction $0<\alpha<1$, use a fresh independent $Z\sim N(0,1)$ for that
split and set

$$
D_1=\alpha D+\sqrt{\alpha(1-\alpha)h}\,Z,
\qquad D_2=D-D_1.
$$

The sum recovers $D$. With $D\sim N(0,h)$, the unconditional variances are
$\alpha h$ and $(1-\alpha)h$ and the covariance is zero. Conditional on $D$,
the two increments must sum to that value. Drawing them independently after
observing $D$ would violate the coupling.

This calculation covers a fixed split. A split chosen using path information
must respect everything already conditioned on, including crossing evidence.
For correlated coordinates, refine their joint driver consistently. For
higher-order methods, preserve any additional stochastic integrals required
by the scheme. Specify a canonical refinement scheme or retain the realised
refinement history. Interval names alone do not ensure consistent overlapping
queries. Numerical agreement of increments and convergence of the simulated
state are separate checks.

In a paired experiment, record which **exogenous** drivers are shared across
runs. Align them by occurrence or underlying path, even if an intervention
changes the event schedule. Endogenous arrivals, order counts and outcomes
can diverge. Report unmatched occurrences rather than pairing events by their
position in the log.

## 6. Multiple clocks and parallel execution

An hourly policy, a continuously evolving funding process and a matching
engine reacting to individual orders can coexist. Each boundary declares
how it supplies inputs between updates.

| Rule | What a consumer may read |
| --- | --- |
| Hold | The last value released to this recipient, with its source time and validity |
| Sample | A value at the declared sampling instant under the applicable observation policy |
| Accumulate | A sum, integral or event collection over a declared window with explicit endpoint inclusion |
| Joint evolution | Values computed by a coupled solver over a common interval, subject to the same guard and commitment rules |

A policy using the last published hourly rate must not interpolate towards
the next unreleased fixing. An internal solver may interpolate a tentative
trajectory for localisation. Such interpolation creates no public signal.

A subsystem may advance privately beyond another subsystem's current time
only if it can prove that no earlier incoming dependency can affect the
result, or if it can discard speculative work and recompute from a consistent
checkpoint. A downstream event must never depend on an invalidated prefix.
A coarse subsystem that can generate a margin breach at 15:57 cannot wait
until its 16:00 reporting cycle to notify a continuously monitored contract.

Independent evaluations may run in parallel. Shared writes, queue insertion,
reductions and numerical branch selection must obey the reference semantics.
For exact replay, fix all order-sensitive reductions and record the supported
arithmetic environment. A new topology or resolution can change which
computations are independent. Revalidate the affected dependencies before
using a cached execution plan.

## 7. Worked run — funding before the deadline

Extend the [settlement example](graph.md) with an illustrative credit facility.
Replace the original restriction on funding sources with access to this
facility. Only posted cash counts. The fund starts with SEK 60, a pending
SEK 50 sale receipt and a SEK 100 obligation at 16:00. The buyer starts with
SEK 80. The check still measures the shortfall **before** any outgoing payment.

The following assumptions belong only to this extension.

| ID | Scenario rule |
| --- | --- |
| `facility.clock` | Starting at 15:55, a lender's continuously monitored capacity grows from SEK 10 by SEK 10 per minute until the first draw. |
| `facility.trigger` | On first reaching SEK 40, the lender sends an offer. Delivery takes one minute. |
| `fund.accept` | On delivery the fund requests SEK 40 if it has no settlement notice yet. The request reaches the lender in the next batch at the same time. |
| `facility.funding` | The lender has SEK 100 cash and transfers SEK 40 on approval, recording an equal loan receivable and fund debt. The offer is single-use. |
| `sale.timing` | C7 settles at 16:01. Its notice arrives at 16:02. No other payments occur. |

The trigger occurs three minutes after 15:55. A proposed continuous advance
to 16:00 must end at 15:58 first. The fund acts on the delivered offer, with
no access to the scheduled future receipt.

| Logical instant | Committed result | Fund cash | Fund debt |
| --- | --- | ---: | ---: |
| (15:55, 0) | Initial state | 60 | 0 |
| (15:58, 0) | Crossing triggers offer, delivery queued | 60 | 0 |
| (15:59, 0) | Offer delivered, request queued | 60 | 0 |
| (15:59, 1) | Loan approved and transferred | 100 | 40 |
| (16:00, 1) | Deadline check records zero shortfall | 100 | 40 |
| (16:01, 0) | C7 settles, notice queued | 150 | 40 |
| (16:02, 0) | Settlement notice delivered | 150 | 40 |

All amounts are SEK. The lender ends with SEK 60 cash and a SEK 40 claim.
The buyer ends with SEK 30. Total cash remains SEK 240. The fund's cash
plus sale receivable less facility debt remains SEK 110 throughout. An
observer restoring the checkpoint immediately after (15:59, 0) must find
one pending loan request and no posted loan.

**Counterfactual.** Change the offer delay to two minutes. Delivery now
occurs at (16:00, 0). The request and deadline check both run in batch 1.
The check reads SEK 60 and records a SEK 40 shortfall even though that
batch commits the loan and leaves SEK 100 cash. Moving the check to batch 2
would restore a zero shortfall. That is a second intervention on contractual
priority. A different worker order must never produce that change.

### Scheduled advances in M2.4

The [executable model](../../crates/millrace/examples/funding/facility.rs)
takes the known crossing as an external occurrence. The issuer sees it
at 15:58 and the fund receives a separate, delayed delivery of that
same offer. Both uses belong to the immutable calendar. The request
depends on the policy's observations at delivery. Continuous guard
detection remains future work.

An `AdvanceIr` in the ledger reserves a new claim ID for the debt.
It names lender and borrower accounts, an offer delivery, a guard, a
response delay and a request occurrence, delivery and inbox. The
[checker](../../crates/millrace-type-checker/src/advance.rs) requires
a positive offer in ledger currency, an unranked delivery strictly
after occurrence and at most one exercise rule for that occurrence.
The request inbox is a dedicated collecting money port at the offer
source and must admit the policy receiving the offer.

The example requests the offered amount unless the policy has received
the notice for C7. Publication emits the request for the next batch.
A suppressed offer creates no request or empty approval batch.

The lender approves in full if opening cash covers the request.
Competing debits from its account at the possible approval instant
are rejected at compilation until a common withdrawal priority rule
is defined. Independent debits and shared credits use one checked
write set. A refusal consumes the request and creates no principal.
A failed or abandoned batch consumes nothing. A successful loan uses
one outstanding principal viewed from opposite sides by lender and
borrower. Interest, repayment and partial draws are outside this model.

The privileged run exposes `pending_draws()` and `loan(debt)`. A reserved
debt has zero principal before funding. The committed batch exposes
`issued_draws()` and `draws()` for requests created and decided, respectively.
Recipient views see only addressed deliveries and authorised balances.

### Advance guards and timing in M2.5d

Each `AdvanceGuardIr` runs at the offer's delivery instant, with the
recipient as reader. It can observe only the following facts.

- `Notice { claim, disclosed }` tests whether disclosure equals the
  configured Boolean. The claim must pay the borrower and the route
  must address the policy. Disclosure requires actual issuance and
  availability by this instant, including a notice due now. A scheduled
  route alone or a settled but undisclosed payment leaves the test for
  `disclosed: true` false.
- `Greater { left, right }` compares two exact ledger amounts in minor
  units. Each operand names `DeliveredMoney` for this offer or a
  `PreBalance(account)` the recipient may read. The ledger owner and
  the account's declared reader have access. All balances precede every
  posting in this batch. Host columns and interventions are unavailable.

For example, the [tests](../../crates/millrace/tests/funding/policy.rs)
give the policy permission to read the buyer's cash. A guard asking
whether cash exceeds SEK 40 sees SEK 80 at the sale instant and SEK 30
one second later. The same scheduler handles both outcomes.

`response_batches` must equal one, even if a guard would suppress the
request. The [successor](../../crates/millrace-symbols/src/event.rs)
keeps the second and checks batch overflow. Validation reserves the
possible debit at exactly that instant. An offer arriving there sees
the balances before the debit and may issue a new request for the next
instant. Abandoning the batch preserves the original pending group.

Longer delays require ordered pending work. Before admitting them, test
two overlapping groups, intervening mail, a simultaneous debit, ordering
and conflict handling, abandonment, retry and restore with both groups
pending. Adjacent successor batches exercise only one pending group.

## 8. Replay, failure and client control

Every run names its replay contract. Record any component with a weaker
guarantee and how that limits comparisons of the whole run.

| Contract | Acceptance criterion |
| --- | --- |
| Exact replay | Same ordered economic events, decisions, topology changes and committed values in the declared environment, excluding wall time and presentation metadata |
| Numerical agreement | Match declared observables at specified instants under stated absolute and relative tolerances. Explicitly specify how discrete outcomes and event times must match. |
| Distributional agreement | Compare named statistics or laws across replicated runs with a predeclared discrepancy measure, uncertainty procedure and acceptance threshold |

A numerical tolerance on a balance does not automatically excuse a different
default decision. For an exact comparison, identify the first divergent
commit, then its pre-state, inputs, ordering rule, assumptions, driver
references and solver results. For an intervention, distinguish the intended
change from the first different downstream consequence. M2.5e exposes
[decision comparisons](results.md#comparing-one-premise-in-m25e) and
[separate issuance and disclosure evidence](restore.md#notice-evidence-in-m25e).
Only delivered messages may inform a recipient's comparison.

Checkpoint only at a consistent commit boundary. Persist or reconstruct all
of the following under a pinned manifest.

- Logical position, consumed boundaries, graph revision, active bindings,
  state ownership and resolved assumption revisions.
- Pending work, cancellation and delivery identities, unread observations,
  outstanding claims and external input cursors.
- Driver state, refinement information, hazard thresholds, guard arming,
  numerical history and any joint solution state needed for branch selection.
- Replay contract, commit sequence, trace references and versioned engine,
  model, data, calendar and numerical settings.

For fixed settlement and numerical activations, follow the
[branch and restore rules](restore.md). M2.3 records independent edits,
independent activations and joint checks at their settlement sequence.
A replay cursor observes all contenders and decisions. A recipient view
binds one reader and exposes only permitted balances and admitted messages
from the latest commit. Recovering a prefix cannot redeliver it to clients. A commit closes a logical
batch. Later batches at the same second can still be pending.

Restore into the same validated context. Reject an incompatible checkpoint
or record an explicit migration as a new experiment. Resetting pending
messages, solver history or the random generator is not a valid restore.

A headless run and a run with external clients share the same semantics.
**Step batch** completes one economic batch, including any needed continuous
advance. **Step time** completes all remaining batches at the current
economic time, or advances to the next active time and drains it if none
remain. Both operations stop at the horizon if no further activation exists.
**Pause** takes effect at a consistent boundary. **Resume** continues with
the same pending work. A model-changing command carries an effective instant,
is validated and enters the recorded input history. Reject a command targeting
a closed instant or branch from an earlier checkpoint.

A viewer consumes authorised snapshots and ordered changes as specified by
the [graph interface](graph.md). It can drop display frames and request a
fresh snapshot. It cannot change a rate, trigger an event or consume a random
draw merely by observing the system.

The [M5 implementation contract](dynamics.md) specifies the tick grid,
release rules, sampler versions, integrator pairings and checkpoint format
used to exercise the continuous example. The scheduled version remains a
control.

## 9. Minimum conformance checks

| Perturbation | Required outcome |
| --- | --- |
| Permute the two withdrawals and their evaluation order | The declared priority still leaves SEK 30. Missing priority reports a conflict. |
| Reverse cancellation and execution input order in one batch | The venue rule alone selects the outcome. |
| Fail validation after a provisional posting | No partial ledger entry, consumed delivery or public output survives. |
| Start the joint clearing iteration at zero | Return the validated pair $(97,6)$ or an explicit solver failure. Never commit an oscillating trial. |
| Split the continuous funding interval at additional numerical times | The exact linear example still produces one offer at 15:58. |
| Change offer latency, then change the check batch | Recover shortfalls of SEK 0, 40 and 0 in the three runs. |
| Restore after request creation and before loan approval | Post one loan and reproduce the remaining economic trace. |
| Revisit an already sampled driver interval | Preserve the prior increment and its joint refinement law under the numerical contract. |
| Change an intensity before its arrival | Carry the integrated hazard forward and retire the stale prediction. |
| Add a same-time feedback loop that never terminates | Stop with a diagnostic and preserve the last committed state. |
| Stop at a horizon with a zero-delay consequence still due | Drain the due consequence and preserve later events in the checkpoint. |
| Vary thread count, playback speed and checkpoint frequency | Meet the declared replay guarantee without additional economic activations. |
