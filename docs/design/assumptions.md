# Assumptions and conditional reasoning

**Design draft · v0.1** · [Axioms](axioms.md) · [Graph](graph.md) · [Expressions](expressions.md)

Suppose a fund submits an order for B after the price of A rises. Did the
order require a one-share lot? The trace can show which lot size the fund
used. To answer whether it was necessary, we must specify which other lot
sizes, returns and policies were admissible.

Millrace keeps three questions separate.

- **Applicability.** Which declarations govern this instance at this instant?
- **Entailment.** What follows in every admissible case under stated premises?
- **Intervention.** What changes if we replace a rule or input and rerun the model?

This document specifies the catalogue, the reasoning queries and the evidence
required for each answer. It leaves the storage format and choice of solver open.

## 1. One catalogue for code and data

Assumption IR stores declarations and revisions. The resolver selects
applicable declarations. The solver determines what follows
from them and reports unknown when evidence is incomplete. Predicates
and constraints must reference the shared [Expression IR](expressions.md)
with the same types and evaluation rules as mechanism expressions.

The current implementation resolves fixed values and instance columns
for a single model snapshot. It validates binding domains.
[M3.1](expressions.md#threshold-derivation-in-m31) derives conditional
thresholds with explicit background values and free inputs.
[M3.2a](#typed-constraints-in-m32a) adds scoped predicates and
[M3.2b](#enforcement-in-m32b) enforces individual requirements.
[M3.2c and M3.2d](#executable-search-in-m32) check joint bounds and finite supports.
The [research register](research.md#which-assumptions-apply) resolves
effective intervals and information vintages for written mechanisms.
Finite quantification and wide support search operate on explicitly
evaluated domains. A finite result does not cover unexamined inputs.

An **assumption** is an identifiable premise used to construct, execute or
analyse a model. The catalogue also indexes definitions, observations and
derived results so the inspector can distinguish their roles. A framework
axiom such as accounting consistency governs every run. A fund's mandate or
a venue's lot schedule belongs to a particular economy.

Declarations from the Rust API, [textual programs](language.md), model data
and generated hypotheses must expose the same information. A researcher
can list all declarations, find the active ones for a run and follow
references in either direction without reading Rust.

| Field | Meaning |
| --- | --- |
| Identity | Stable ID, immutable revision and a human-readable name |
| Category | Definition, accounting identity, physical constraint, contract, institutional rule, behaviour, stochastic law, empirical estimate or numerical approximation |
| Content | Typed value, expression, predicate, distribution, mechanism reference or explicitly unresolved obligation |
| Scope | Target IDs or selector, bound indices, effective interval and applicability guard |
| Origin | Source location, rationale, evidence or calibration reference, data vintage and availability when relevant |
| Dependencies | Referenced declarations, driver IDs, graph bindings and consuming roots |
| Variation | Admissible alternatives, units, bounds and whether a replacement needs a different model definition |
| Access | Who can inspect the declaration, its inputs, its resolved value and its evidence |

A revision changes when the meaning, value, scope or provenance changes.
An instantiated reference includes the revision and the bound entity IDs.
A shared definition can therefore govern several venues without conflating
their instances. Never merge IDs because two values happen to agree.

For example, the following is an illustrative catalogue record. Its value
is a scenario choice, with no claim about an actual exchange.

```yaml
id: venue.B.lot_size
revision: 1
name: Whole shares per trading lot
category: institutional_rule
target: venue.B.order_grid
scope:
  instrument: B
  phase: continuous
  effective: {from_inclusive: session.open, until_exclusive: session.close}
content:
  value: 1
  unit: shares_of_B_per_lot
alternatives: [1, 2]
origin: examples.cross_asset.scenario
rationale: Compare two order grids for the same desired purchase.
access: public_in_scenario
```

Here the effective interval includes the opening instant and excludes the
closing instant. The catalogue derives the reverse reference from the order
root that reads this binding. The two alternatives define the intervention
domain. Only one value applies to a particular order.

### Typed constraints in M3.2a

A snapshot has one effective revision per ID. An `AssumptionIr` contains
either a binding or a [constraint](../../crates/millrace-assumption-ir/src/constraint.rs)
in `AssumptionContentIr`. Both `InputIr::Assumption` and `ConstraintUseIr`
pin an `AssumptionRef` containing the ID and revision. A stale reference
reports the available revision. Missing declarations and wrong content
kinds have distinct reasons. Metadata accepts borrowed static strings or
owned text. The descriptive scope field is for readers.

Use `ModelBuilder::attach_constraint` or insert the same use into
`ModelIr::constraints`. Each use names one output root. A second use
of the same premise ID on that root is an error, even with a different
role or revision. Distinct roots sharing one expression can have different
requirements. The roles have the following meanings.

| Role | Meaning |
| --- | --- |
| `Required` | Execution must establish this predicate when applicable. A later check is permitted. |
| `RequiredStatic` | Compilation must establish the guarantee before execution. |
| `Candidate` | Investigate the predicate without assuming it or restricting execution. |

`PredicateIr::Holds` takes a Boolean operand. `Compare` takes two
operands of identical type, including numerical domain, currency and
instrument. Quantities allow equality and strict or inclusive ordering.
Booleans allow equality. Use ordinary expression definitions for arithmetic
and typed fixed inputs for constants such as one share per lot. Each
constraint can also name a Boolean guard. An absent guard is active.
A fixed Boolean input settles applicability. A column or expression
guard stays explicit as `Guarded`. Even a statically inactive declaration
must be well formed. This slice covers root scope and one snapshot.
Instance selectors, intervals and time-dependent overrides remain future work.

`analyze_constraints(model, roots)` checks all uses on those roots
in caller order, requirements first and then candidates by ID within
each root. It returns a `TypedConstraintSelection`. Inspect
`constraints()`, `applicability(index)`, `operand_type(operand)`,
`dependencies()` and `resolved_inputs()`. Applicability says when to
test a predicate. Its truth is a separate question.

Execution validation ignores candidates, including a malformed research
query. The [required assumption rules](#checking-required-assumptions)
apply to the requirements attached to the selected outputs.
See the [example](../../crates/millrace/examples/constraints.rs) and
[tests](../../crates/millrace/tests/constraints.rs).

### Enforcement in M3.2b

`validate_outputs` solves each required use independently after type
checking. Inspect `requirements()` on the validated selection for the
authored declaration, use, output index and resolution. A false guard
gives `Inactive`. A predicate established whenever applicable gives
`Proven`. Both retain the use and revision without emitting a comparison.
Keep named fixed bindings reached by the typed requirement or guard
even when the output needs no numerical read. A revision change must
invalidate that plan at equal values. A literal without a binding can
still disappear during folding.

The [solver](../../crates/millrace-assumption-solver/src/solve.rs)
propagates exact fixed values, totality and known faults in expression
order. It can also use positive prices, integer lot sizes of at least one
and comparisons of an operand with itself when evaluation is total.
For example, a required one-share lot rejects a fixed two-share rule.
A column of valid lot sizes guarantees at least one share but leaves
equality to one open. A domain proof retains the column check even
when no output otherwise reads it.

An active contradiction produces `MR-C005`. A demanded, statically
known arithmetic fault produces `MR-C006`. A fault in an inactive arm
is harmless. When the solver cannot decide, `RequiredStatic` rejects
the selection with `MR-C004`. Ordinary `Required` gives `Deferred`.
For example, a false predicate behind a column guard only fails on
rows where that guard holds.

`ExecutionPlan::validate_instance` checks column domains. Inputs can
change afterwards. Each activation checks the actual selected values
before evaluating outputs, including observations supplied by the
scheduler. A false predicate gives `MR-R004` with the physical row,
instance, output, revision and comparison evidence. Arithmetic faults
remain `MR-R003`. The runtime publishes no part of a failed batch.
The [example](../../crates/millrace/examples/requirements.rs) uses
the model assignments or failed input row to explain the total.
M3.2c additionally intersects unconditional lower and upper bounds,
including equalities, on a shared expression or physical column across
the selected outputs. A clash identifies both uses and their revisions
with `MR-C007`. Integer strictness excludes adjacent endpoints. The
absence of a clash establishes no general feasibility claim. Unknown
guards still require activation checks.

The [bound checker](../../crates/millrace-assumption-solver/src/bounds.rs)
also canonicalises pairs of dynamic values by expression or physical
column. Reversing the pair reverses the comparison. Intersect their
ordering against zero without computing a difference. Thus `x <= y`
and `y < x` conflict, while `x <= y` and `y <= x` admit equality.
This reasoning applies to unconditional requirements. Longer chains
and nonlinear relationships may remain undecided.

## 2. Resolution in space and time

A declaration may be global, local to a subsystem or bound to specific
entities, instruments, venues, sessions and logical instants. Use the
[graph's logical time](graph.md), including the batch within a timestamp.

For declaration $a$, instance $i$ and instant $\tau$, let $S_a(i)$ be the
scope match, $I_a$ its effective interval and $g_a$ its guard. Applicability
is the conjunction

$$
\operatorname{active}(a,i,\tau)
= S_a(i) \land (\tau\in I_a) \land g_a(i,\tau).
$$

Evaluate guards against the declared snapshot and information view. Membership
in an index, a regime switch and a session phase are dependencies. If a
guard remains unresolved, retain both feasible branches for analysis. A
concrete activation must resolve every guard needed for its effects.

Resolve declarations in this order.

1. Pin the model revision and eligible data vintages. Bind targets, units
   and effective intervals. Reject dangling references and ill-typed guards.
2. Select applicable declarations. Reject circular applicability unless a
   declared joint rule resolves it. A guard cannot establish itself.
3. For each single-valued binding require one effective producer. An override
   explicitly names the displaced revision and scope. Preserve both in the
   manifest. Reject competing assignments without a unique resolution.
4. Conjoin all applicable constraints. A local rule cannot silently weaken a
   second applicable constraint. Report incompatible constraints together
   with the scope and time at which they overlap.
5. Freeze the resolved inputs for the activation. Record defaults, overrides,
   guard outcomes and source references. Re-evaluate time-varying bindings
   at their declared activation points.

For example, a two-share auction lot and a one-share continuous lot can
coexist. If both assign the same venue's lot size during continuous trading,
report the binding conflict even if one declaration was loaded later.

An effective instant and a disclosure instant serve different purposes. A
venue can enforce a rule before a participant receives the notice. The
participant's belief and the venue's validation rule then use different
bindings. A corrected estimate published tomorrow cannot replace the
researcher's observation in yesterday's decision.

### Checking required assumptions

Distinguish a requirement of the selected model or scenario from a
candidate restriction a query is testing. Evaluate applicability first.
For a required predicate, use the bindings and independent facts in
scope. A predicate cannot serve as its own proof. Check the joint
consistency of requirements as well.

| Evidence available during compilation | Required behaviour |
| --- | --- |
| The declaration cannot apply | Skip the requirement in that scope. |
| The predicate holds whenever applicable | Discharge the check and retain its dependencies. |
| An applicable requirement is provably false, or active requirements conflict | Issue a [compiler error](language.md#assumption-errors) and reject the affected selection. |
| Applicability or truth depends on a later input | Preserve a permitted guarded check at binding or activation, before relying on the predicate. If a static guarantee is required, report an unproven obligation and reject the selection. |

A possible failing input alone does not violate a precondition on
admitted inputs. An explicit guarantee over **all** admitted inputs,
however, is disproved by one valid counterexample. Report the witness
when authorised. Never label an incomplete proof as a violation.

For a query about a particular case, distinguish satisfied, violated,
unknown and inapplicable premises. A failed candidate can rule out one
support for that case while another support holds. Keep counterexamples
and inconsistent candidate subsets available as analysis results.
They do not make the underlying model invalid.

## 3. What a reasoning query means

A query fixes the target claim $H$, its quantifiers, instance scope,
horizon, observer, arithmetic interpretation and admissible domain. It also
partitions premises into a **background** $B$ and a finite set of **candidate
premises** $C$. Here $B$ denotes the background theory, distinct from the
instrument named B in the example.

The background fixes the meanings of variables, identities, mechanism
equations and every premise held constant for this query. Candidate premises
are individually selectable restrictions. The partition is part of the
answer. A policy fixed in the background has not been tested for necessity.

For a set $S\subseteq C$, define the set of admissible cases

$$
\Omega(S)=\left\{\omega\in\Omega_B:
       \bigwedge_{a\in S}\phi_a(\omega)\right\}.
$$

Here $\Omega_B$ is the domain satisfying the background and $\phi_a$ is the
predicate contributed by the bound declaration. A conditional rule contributes
$g_a\Rightarrow p_a$. To ask what follows **when it applies**, require $g_a$
in the query domain and check that this domain is inhabited.

Removing a candidate relaxes a restriction. It must leave the symbols defined.
For example, abstract a lot size to a positive variable over its allowed values
before asking whether a specific value is needed. Deleting its producer from
an executable graph would instead leave an unbound input.

### Consistency before inference

Write $T_S$ for the conjunction of the background and selected predicates.
First establish that $T_S$ has a model and that $H$ is defined throughout
the queried domain. Report ill-typed inputs, undefined operations and missing
bindings as diagnostics. A failed computation is never a counterexample.

For a total Boolean claim, check the following two queries.

| $T_S\land H$ | $T_S\land\neg H$ | Conclusion |
| --- | --- | --- |
| Satisfiable | Unsatisfiable | $H$ is entailed |
| Unsatisfiable | Satisfiable | $\neg H$ is entailed |
| Satisfiable | Satisfiable | Contingent. Return a witness for each outcome. |
| Unsatisfiable | Unsatisfiable | Inconsistent premises. Block inference and explain the conflict. |

If evidence is insufficient to classify a query, return **unknown** with the
remaining obligation, unsupported operation or exhausted budget. Preserve any
witness already found. A single valid counterexample defeats a universal
claim even if the opposite universal claim remains open.

For a contradiction, return the conflicting IDs and bindings. An
inclusion-minimal conflict is inconsistent and becomes consistent after
any single member is removed, with the background fixed. If the background
alone is inconsistent, diagnose it first. Label partial reductions as such.

A stochastic query must say whether a case is a realised trajectory or a
probability law. A path predicate, an almost-sure statement and an expectation
bound have different quantifiers. One exceptional path can refute a claim
about every path while having zero probability under a specified law.
Finite simulations provide estimates and uncertainty under their sampling
assumptions. They do not prove a universal law.

## 4. Which assumptions matter?

Define $S\Vdash H$ to mean that $\Omega(S)$ is nonempty and every case in
it satisfies $H$, under the fixed query above. Answer the following questions
independently.

| Question | Evidence required |
| --- | --- |
| Was an entry used? | A reference in the actual trace or derivation |
| Is $S$ sufficient? | $S\Vdash H$ |
| Is $S$ inclusion-minimal? | $S\Vdash H$ and a counterexample to $H$ after removing each member separately |
| Is an ID indispensable in the current set $S$? | $S\Vdash H$ and removing that ID admits a counterexample |
| Is a condition $P$ necessary for $H$ in the background? | A witness for $B\land H$ and a proof that $B\land H\land\neg P$ is unsatisfiable |
| Does changing a rule alter the outcome? | A specified intervention, its comparison baseline and an argument or paired evaluation |

An inclusion-minimal support may be larger than another support. A minimum
cardinality claim requires ruling out every smaller size. If $B$ alone
entails the claim and is consistent, the empty set is a valid support.

### Finding one support

Start with a consistent, sufficient set and a fixed ordering of candidate IDs.
The following deletion procedure applies to **conjunctive restrictions with
fixed meanings**. For this search require a total claim on the relaxed
background domain.

```text
S = initial support
for a in ordered candidates of S
    trial = S without a
    check trial together with the negation of H under B
    if unsatisfiable
        S = trial
    if satisfiable
        retain a and save the counterexample
    if unknown
        retain a and record the open obligation
return S and its evidence
```

Every deletion enlarges the admissible set, so consistency survives and
a saved counterexample remains valid through later deletions. The final
set is sufficient. Certify minimality only when every remaining member has
a valid deletion witness. The order can select different supports.

To find **all** supports in a finite catalogue, one reference procedure
enumerates subsets in increasing size, skipping supersets of a known support
and supersets of a known conflict. For a candidate
support, certify minimality by checking its single deletions. Report the unexplored frontier on interruption.
A claim of completeness requires every subset to be decided or soundly pruned.
The worst case is exponential.

Changing a policy, activating a default on removal or rebinding a driver can
change the meaning of the remaining declarations. Use an intervention for
those questions. The deletion argument does not apply.

## 5. Worked example — two explanations for one order

Use the [cross-asset threshold](expressions.md) with initial wealth
SEK 100,000, target weights 0.4 and 0.3, and a B price of SEK 25 per share.
Keep the initial allocation, absence of other flows, information, valuation
and whole-lot order policy fixed. Let $r$ be the simple return of A in
$[0,0.01]$ and let $L$ be the number of shares per lot, either 1 or 2.

Extend the example with an explicit access condition $e$. When the venue
accepts submissions, the policy sends the computed buy order if positive.
When closed, the policy sends nothing. Both states are admissible at the
decision under study. The claim $H$ is that the fund submits at least one
buy lot of B at that decision.

$$
H \iff e \land
\left\lfloor\frac{12000r}{25L}\right\rfloor\ge1
\iff e\land r\ge\frac{L}{480}.
$$

The catalogue exposes the following candidate restrictions. The short names
are local to this example.

| Symbol | ID | Predicate |
| --- | --- | --- |
| $E$ | `access.open` | $e$ |
| $R$ | `shock.lower_bound` | $r\ge1/480$ |
| $S$ | `venue.B.one_share` | $L=1$ |
| $T$ | `shock.stronger_bound` | $r\ge1/240$ |

The predicate `venue.B.one_share` restricts the existing `venue.B.lot_size`
binding. It does not create another producer. The two return bounds are
restrictions on the same variable.

### Complete set of minimal supports

With the venue open, the following partition exhausts the two possible
lot sizes and three distinct return regions for the Boolean claim.

| Return region | One share per lot | Two shares per lot |
| --- | --- | --- |
| $0\le r<1/480$ | No order | No order |
| $1/480\le r<1/240$ | Order | No order |
| $1/240\le r\le0.01$ | Order | Order |

With the venue closed every cell yields no order. Therefore

$$
H\iff E\land\bigl(T\lor(R\land S)\bigr).
$$

There are exactly two inclusion-minimal sufficient sets, $\{E,T\}$ and
$\{E,R,S\}$. Without $E$ a closed venue defeats any set. Without $T$, omitting $R$
admits a zero return, and omitting $S$ admits a two-share lot at the lower
threshold. Both defeat a guarantee.

| Support | Removed ID | Counterexample satisfying the remaining premises |
| --- | --- | --- |
| Both | $E$ | Closed, $r=1/240$, $L=1$ |
| $\{E,T\}$ | $T$ | Open, $r=0$, $L=1$ |
| $\{E,R,S\}$ | $R$ | Open, $r=0$, $L=1$ |
| $\{E,R,S\}$ | $S$ | Open, $r=1/480$, $L=2$ |

**The ID $R$ is dispensable in the presence of $T$, yet the condition
$r\ge1/480$ is necessary for every order.** The stronger bound implies the
weaker one. Intersecting the sets of IDs would miss that necessary condition.
Conversely, an open venue and a return of exactly $1/240$ permit an order
with $L=2$, disproving necessity of the one-share rule.

The supported domain matters. If the lot-size domain admits three shares,
$E$ and $T$ no longer suffice. At $r=1/240$ the fund wants SEK 50 of B and
the smallest order costs SEK 75. Invalidate the deduction that depended on
the old domain, even though neither selected premise changed.

With $L$ in $\{1,2,3\}$ and the same candidate IDs, the minimal supports
are now $\{E,R,S\}$ and $\{E,T,S\}$. This makes the one-share ID necessary
to obtain a guarantee **using this catalogue**. An order with a two-share lot is
still possible, so the one-share condition remains unnecessary for the outcome.

### A different question about a particular decision

Hold $e$ true and $r=0.004$ fixed. The desired purchase is SEK 48.
Replacing the one-share lot with a two-share lot changes the order from one
lot to zero. At $r=0.005$, the same replacement changes the order from two
lots to one. In the second case the submitted **share count** stays at two
and $H$ stays true. The intervention result depends on the chosen observable.

The [M2.5e comparison](results.md#comparing-one-premise-in-m25e)
executes both pairs and a closed-venue control with the same stable
instances. Its first changed operation is the lot cost when the venue
is open. The evidence applies to each fixed background separately.

The derivation concerns submission. It supplies no prediction about fills
or subsequent returns without additional mechanisms and observable evidence.

### Executable search in M3.2

The [catalogue](../../crates/millrace/examples/rebalance/research.rs)
declares E, R, S and T in that order. The generator receives no fund IDs
or expected formula. `analyze_supports` consumes a single-root derivation,
a `ThresholdDomain` and explicit subset and region budgets. The returned
answer retains the derivation, domain, tested revisions, regions and
indexes to both kinds of witnesses. Mask bits are local to the candidate
order in that answer. Recompute when the domain or background changes.

1. [Check definedness](../../crates/millrace-symbolic-analysis/src/domain.rs)
   over the entire background, before restricting it with candidates.
   Bound unreduced numerator magnitudes and denominators through every
   operation, including both branches. A possible zero divisor or
   overflow leaves the proof open even when a narrower proof might
   succeed. Empty ranges and missing assignments have separate errors.
2. [Resolve predicates](../../crates/millrace-hypotheses/src/predicate.rs)
   from the same model. Admit fixed arithmetic, direct axis comparisons
   and Boolean guards. A false guard satisfies the implication. A case
   report calls it inapplicable and discloses no predicate values.
   Missing observations remain unknown. Unsupported operations and
   incomplete derivations stop inference.
3. [Partition](../../crates/millrace-hypotheses/src/partition.rs) both
   guard states and each allowed positive integer parameter. For each,
   sort the interval endpoints, candidate and required cuts, and the
   derived threshold. Keep every distinct point and every open interval.
   The supported comparisons have constant truth inside each interval
   because their only possible transition is at a cut. A mediant supplies
   an interior witness. The proof covers the mathematical interval.
   For checked execution the example certifies reduced input denominators
   through 1,000,000. Larger values may execute but have no such guarantee.
   An unrepresentable witness blocks classification.
4. [Classify](../../crates/millrace-hypotheses/src/search.rs) admitted
   regions by their satisfied candidate mask. Propagate a positive and
   a negative witness independently to subsets. No witnesses means empty,
   both means contingent, only negative means refuted and only positive
   means entailed. Certify minimality only with a negative witness for
   every single deletion. If the budget cannot cover the full partition
   or subset table, the entire frontier stays open.

### Resumable minimal support search

Use [MinimalSearch](../../crates/millrace-hypotheses/src/sparse.rs)
when only the minimal supports are needed. It shares the dense path's
definedness checks and certified partition. Candidate sets store a single word
inline or a slice of words sized from the premise count. Use
`selection(indices)` to form a set and `indices()` to inspect one. `advance(limit, emit)` bounds branch visits and streams
only inhabited supports with negative witnesses for every single
deletion. Use `witness(mask, prediction)` for the same representatives
as the dense analysis. Retain the search object to continue.

Each entry in `frontier()` describes masks containing all required bits
and any subset of the optional bits. A negative case forces a future
support to include a premise that case fails. Branch on the first such
premise, removing earlier alternatives from later siblings. Each remaining
minimal support belongs to exactly one branch. No positive case means
no extension can be inhabited. An entailed mask excludes every strict
superset from minimality. Only an empty frontier establishes completeness.

For K premises the frontier holds at most max(1, K) branches, each
with two masks of ceil(K / word bits) words, and shares one partition. Its worst-case time remains exponential.
Complete subset export still requires the dense analysis. See the
[controls](../benchmarks/m3-followup.md) for the crossover.

## 6. Evidence, invalidation and inspection

Each answer must expose enough information to reconstruct and challenge it
from a non-Rust client.

- **Query.** Claim and expression revisions, quantifiers, observer, horizon,
  domain, background IDs, candidate IDs and any guarded cases.
- **Resolution.** Bound instances, effective values, sources, overrides,
  visibility, units and guards evaluated or left open.
- **Evidence.** Status, derivation steps, counterexamples, conflicts, support
  sets, outstanding obligations and search coverage. Mark numerical estimates
  with their uncertainty, method and run references.
- **Interventions.** Baseline and replacement revisions, held-fixed inputs,
  driver coupling, recomputed outputs and the first divergent event when
  traces are comparable.

Index cached answers by their complete semantic dependencies. Include
background domains, rejected alternatives that influenced resolution,
numerical interpretation and scope membership. Invalidate transitively
when a dependency changes. Adding a candidate can change the completeness
of a support search while leaving an existing sufficiency proof intact.
Keep historical answers addressable under their original revisions.

Enforce access restrictions on IDs, resolved values, proof steps and witnesses.
A privileged explanation can reveal a hidden holding through a bound. If a
view cannot disclose the evidence, mark it restricted and keep it out of
participant decisions and point-in-time research features.

## 7. Minimum conformance checks

| Case | Expected result |
| --- | --- |
| Two assignments compete for one lot-size binding | Report both revisions and the overlap. Loading order cannot select a winner. |
| Require $L=1$ and $L=2$ as simultaneous constraints | Return an inconsistent context and the conflicting predicates. Derive no order claim. |
| A rule applies only to auctions, but the query excludes auctions | Mark the auction branch unreachable. Do not present an auction prediction. |
| A required guard depends on an unresolved policy | Preserve the open obligation. Block affected execution if the activation requires it. |
| No restrictions beyond the worked background | Return a case with an order and a case without one. |
| Search all 16 subsets of the four example IDs | Return exactly the two minimal supports and deletion witnesses above. |
| Stop after proving only one support | Report partial coverage. Certify minimality only with its deletion evidence. |
| Extend the lot domain to include three shares | Withdraw the two-premise guarantee and show the SEK 50 counterexample. |
| Change the lot size at a 0.50% return | Distinguish changed lots, unchanged shares and unchanged order presence. |
| Inspect an old run after a rule revision | Recover the original effective declaration and restrict its evidence to authorised observers. |
