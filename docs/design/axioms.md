# Millrace design axioms

Millrace models an economy as a changing network of participants, resources,
contracts and mechanisms. The same model should support simulation, visual
inspection, debugging and the generation of testable hypotheses.

Every frontend shares the same [semantic IR](architecture.md#ar01-semantic-ir-execution-ir-and-runtime-state).
The guarantees below apply equally to a program built in Rust, lowered
from text or produced by a hypothesis generator.

These axioms govern the **framework**. Each simulated **economy** supplies its
own institutions, behaviour, constraints and sources of uncertainty. For
example, the engine must enforce a declared trading calendar. Whether a market
closes overnight belongs to the model.

The identifiers A01–A16 are stable references for design discussions, tests and
diagnostics. These are design requirements for the engine under development.

## Model structure

### A01. Compositionality

A mechanism can contain a graph of other mechanisms, recursively. Each subsystem
declares its inputs, outputs, state ownership, timing and permitted effects.
Collapsing a subsystem preserves every dependency across its boundary, including
the original endpoints. A subsystem is closed only with respect to the flows
that cannot cross that boundary.

### A02. Explicit dependencies

Every read, write, transfer, observation and shared driver has a declared
dependency. Give nodes and relationships stable identities. Record when a
relationship becomes effective and when it ends. An order, a transfer of title
and a report of the trade have different effects even when they involve the
same participants. A path through the graph alone establishes no causal claim.

### A03. Emergence

At the chosen resolution, derive aggregate outcomes from the mechanisms that
produce them. In a simulated exchange, participants submit orders and the
matching rules determine execution prices. Do not independently evolve those
same prices with a second process. Mark any externally supplied prices, replayed
series or aggregate approximations as boundary inputs to the experiment.

### A04. Accounting consistency

Every transaction must reconcile across the affected accounts and counterparties.
Record outstanding claims between execution and settlement. Model creation,
destruction, revaluation and transfers separately. A bank loan can increase
deposits while creating a corresponding liability for the borrower.

Validate the applicable identities at each atomic commit. Reject inconsistent
updates with the affected entries and the identity that failed. A modelled
default is a valid economic event with explicit accounting consequences.

### A05. Explicit stochasticity

Give each source of randomness an identity, scope and declared dependence on
other sources. Several mechanisms may consume the same weather shock. Record
independence assumptions as explicitly as correlations.

Distinguish a hidden state from a random innovation. A participant can have
unknown holdings even if every transaction was deterministic. A stochastic
mechanism whose law is unresolved may appear in the design graph. A run that
needs it must supply a specification or an explicitly identified approximation.

## Execution

### A06. Information locality

Separate the full economic state, each participant's information and the
researcher's point-in-time observations. Record both occurrence and availability
times, including revisions. Decisions may use only information available to
that participant at the decision time. Privileged debugging access must never
leak into an agent policy or an empirical predictor.

### A07. Temporal consistency

Declare how continuous evolution, discrete events and independent calendars
interact. Specify which state an event reads and when its effects take place.
Resolve simultaneous dependencies through an explicit ordering, an atomic
batch or a declared joint solution. Accidental iteration order must never
decide who receives a fill or whether a deadline was met.

### A08. Dimensional consistency

Quantities carry the units and economic identities needed to interpret them.
Validate currencies, instruments, contract multipliers, rates, time bases and
discrete increments. Converting EUR to SEK requires a dated exchange rate with
a declared quotation convention. A quantity in lots requires a lot size before
it can be added to a quantity in shares.

## Assumptions and experiments

### A09. Assumption transparency

A researcher must be able to enumerate the assumptions of a run without
knowing the Rust codebase. Provide one searchable catalogue covering both
external model data and named declarations in code. Each entry has a stable
ID, category, statement or expression, scope, source location, rationale and
applicable units or admissible values. Link it to the mechanisms that use it.

Keep definitions, accounting identities, physical constraints, institutional
rules, contract terms, behavioural hypotheses, stochastic assumptions,
empirical estimates and numerical approximations distinguishable. Record the
resolved values, defaults and overrides with the run. Hidden constants that
change economic outcomes violate this axiom.

### A10. Counterfactual accessibility

An experiment can replace any logically admissible assumption, mechanism or
input by ID. Record the baseline, intervention, quantities held fixed and
random drivers shared across runs. Recompute downstream effects. If an
intervention violates an invariant or requires another change, report the
conflict before running. A comparison changing several assumptions must
identify all of them.

### A11. Resolution substitutability

A stochastic approximation, a deterministic rule and a detailed subgraph may
implement the same external contract. Substitution must preserve units,
timing, information access, accounting obligations and links to shared drivers.
If resolution changes during a run, specify how to transfer state, pending
events and outstanding claims exactly once.

Interface compatibility alone says nothing about statistical equivalence.
For each equivalence claim, specify the aggregation mapping, observables,
input scenarios, horizons and tolerances. Compare responses to interventions
as well as baseline distributions.

### A12. Reproducibility

Preserve a run manifest identifying the engine and model revisions, initial
state, data vintages, assumption catalogue, interventions, random generators
and stream assignments, solver settings and event-ordering rules. Declare
whether replay promises identical events, numerical agreement within stated
tolerances or distributional agreement. A seed alone is insufficient.

### A13. Traceability

A result must be traceable to the events, inputs, observations, equations,
assumptions and random draws that produced it. Retain the trace or enough
information to reconstruct it by replay. Distinguish potential dependencies
in the model from dependencies exercised during a particular run.

For debugging, locate the first divergent event between comparable runs.
For research, distinguish an assumption used by a computation from one shown
to be necessary for a claim. Record whether the evidence is a derivation, a
simulation comparison or an empirical test.

### A14. Falsifiability

A generated empirical hypothesis must identify its mechanism, assumptions,
observable variables or proxies, information available at prediction time,
horizon, relevant population and an outcome that would contradict it. Keep
claims requiring inaccessible state labelled as simulation findings until
an observable test exists.

Separate evidence for a mechanism from evidence for a tradable edge. The
latter requires a specified benchmark, execution costs, risk exposure and
validation that accounts for the hypothesis search. Failure to reject a
mechanism alone establishes neither profitability nor truth.

### A15. Experimental safety

Millrace must prevent acceptance of a result that violates an applicable
information, temporal, dimensional, accounting, stochastic, numerical,
contractual or experimental requirement. A conclusion must state its
domain of validity and stay within the strength of its evidence.

Reject established violations during compilation. Require proof where
the rule is static. Carry every remaining executable check with its guard
and enforce it before dependent publication. Withhold a conclusion when
its required evidence is unresolved. Preserve valid negative findings.

Make every external assumption explicit, scoped and traceable through
all dependent results. Trust cannot override a failed check or manufacture
evidence. Composition, abstraction, substitution, optimisation, replay
and changes of representation must preserve these guarantees.

The [experimental safety design](experimental-safety.md) defines the seven
obligations and their Edition 1 release tests. The guarantee concerns
the declared experiment under its recorded premises. The premises and
the model's adequacy in the world remain open to scientific challenge.

### A16. Resource independence

A valid program must remain valid when its size, declaration order,
dependency depth, work or data volume exceeds any example or benchmark.
The compiler, VM and engine must never infer an admission limit from the
development machine, a guessed future machine or a private file layout.

Derive storage and work from the problem. Keep compact fast paths only
with an equivalent path for larger inputs. Detect cycles by identity.
When an external format imposes a restriction, enforce it at that boundary.
Check arithmetic and allocation failures before publishing dependent
results. Distinguish representability from exhaustion of resources.

The caller may explicitly budget work, evidence or memory. Preserve that
decision across continuations and replay. An incomplete search or a
cancelled run cannot establish a conclusion. Test both sides of each
representation change, including the requested failure of a bounded run.

## Interface for external clients

The Rust engine must run without a GUI. A client written in another language
must be able to inspect and control a simulation through a documented,
versioned, language-neutral interface. The transport and encoding remain open.

| Client operation | Engine responsibility |
| --- | --- |
| Explore the graph | Expose stable IDs, hierarchy, typed links, boundary endpoints, units and assumption references. |
| Inspect a run | Supply the manifest, a snapshot at a known event sequence and ordered changes after that sequence. |
| Replay or reconnect | Expose simulation time, ordering within a timestamp and enough information to detect a gap and resume from a consistent snapshot. |
| Explain a result | Resolve a result ID to its trace under the requested observation permissions. |
| Compare experiments | Expose the intervention set, shared inputs, run IDs and differences in outputs. |
| Control execution | Validate commands such as pause, step and resume. Record any command that changes simulated outcomes. |

The engine owns economic state and rules. Layout, rendering, playback speed
and client connection status must not affect simulated outcomes. A slow client
may skip display frames and resynchronise. It must be able to distinguish a
missing update from a period with no economic activity.

## Worked example — a payment deadline

Suppose a fund owes SEK 100 at 16:00, has SEK 60 available and expects SEK 50
from a completed sale. Its contract counts receipts settled at or before the
deadline. The fund has no other funding source. These are scenario assumptions.

| Settlement event | Cash available at the deadline before payment | Shortfall |
| --- | ---: | ---: |
| 15:59 | SEK 110 | SEK 0 |
| 16:00, settlement processed first | SEK 110 | SEK 0 |
| 16:01 | SEK 60 | SEK 40 |

The sale creates a receivable. Settlement replaces that claim with cash. Counting
both would violate A04. The middle case exercises A07. If the settlement notice
arrives at 16:02, an agent relying on that notice cannot use it to make a
decision at 15:58, even when a debugger can see the eventual outcome (A06).

An experiment can move the deadline while preserving the original settlement
event, then separately allow participants to adapt their behaviour (A10).
The trace should show whether the difference came from timing, a changed
decision or both (A13). Predicting additional sales would require a further
assumption about how the fund responds to a shortfall (A14).
