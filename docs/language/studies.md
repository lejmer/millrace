# Studies and evidence

[Edition 1](README.md) · [Fund program](examples/rebalancing.mr) · [Cases](conformance.md)

For a calendar binding, a named measurement (`record name = ...;`) or a
service change (`intervene path = ...;`), apply [D1–D5](deployments.md).
The ordinary study rules below govern port bindings and two-arm blocks.

## R1. Background and binding

A `scenario` packages reusable instance declarations, bindings, definitions,
premises and obligations. It can be partial. A study supplies its own
background in the same way. All items are declarative. Resolve each
`using S;` to one visible scenario, recursively instantiate its contents
in the including scope and preserve both declaration and inclusion IDs.
Reject cycles, repeated inclusion of the same scenario through any path
and name conflicts. Two studies including S have separate instances.
An inherited contract keeps its original lexical environment and applies
to each case using that scenario.

`bind p = e;` supplies a fixed value at the named instance's `in`,
`param` or unsourced `obs` port. Check e at the port type. Resolve all
paths through visible instances and use the fully resolved port identity.
Require authority to supply the value, including an observation's time
and provenance. Binding a sourced observation, driver, state, derived
value, premise or output is invalid. The same restrictions apply to
`domain` and `intervene`, which additionally require permission to vary
the port. One port can have at most one explicit producer across the
expanded scope, including links, input columns, bindings, domains and
interventions. Reject even equal duplicate assignments. Any explicit
producer displaces a parameter default. Retain the displaced declaration.

Binding expressions, domain bounds, set elements and arm assignments
may depend only on constants, fixed background values and pure
computations over them. Resolve such dependencies topologically, including
through local `def` declarations. Reject a cycle, an arm-dependent
assignment or a dependency on an outcome. A fixed value is identical in
both arms and for every point of the study. A scenario `def` or premise
used for analysis may additionally read permitted instance values.
Recompute it in each case.

For a concrete selection require a producer for each needed port, applying
defaults last. In a symbolic study, each remaining unbound accessible
port ranges independently over its entire valid type domain unless linked
or restricted. Keep these free variables in the answer. Reject an
unresolved route, inaccessible value or missing operation. Never turn
a missing delivery into a symbolic unknown.

## R2. Forms and cardinalities

For an experiment containing `record p every duration;`, apply the
[specialised periodic rules](models.md#m12-periodic-recording) instead.
The table gives all other permitted study items in addition to the background.
An omitted item is forbidden. Order never changes scope. Reject a repeated
request of the same kind for the same resolved subject.

| Form | Required | Optional |
| --- | --- | --- |
| `expt` | One or more `record` requests | Domains, interventions, `given` and `explain difference` |
| `query` | Exactly one Boolean `target` and exactly one of `derive p`, `find minimal supports` or `prove` | Domains, `given`, candidates for support search and compatible explanations |
| `hyp` | Exactly one Boolean `expect` and exactly one of `find counterexample` or `prove` | Domains, interventions, `given` and `explain counterexamples` |

`explain difference` requires an intervention. `explain derivation` applies
to any query. `explain counterexamples` applies to support searches,
proof requests and hypothesis searches. A `candidate` path must name a
visible Boolean premise. Reject a duplicate candidate or a premise already
required unconditionally for the same selection. An empty candidate
pool tests the background alone. Candidate selection changes no executable
check. A study cannot read another study's results by naming its declaration.

## R3. Cases and filters

A `domain` supplies a variable with the named port's type. A set lists
one or more distinct values with equality defined by V3. Validate each
element and reject duplicates after conversion. For ordered numeric
types `lo..hi` means `lo <= x && x < hi` and `lo..=hi` includes the
upper bound. Intersect with the valid port domain. Check endpoint
representability in the underlying quantity type. An empty intersection
or reversed interval denotes an empty domain. No implicit step, density
or probability distribution follows from an interval.

Take the Cartesian product of the domains, free variables and declared
external cases, respecting any explicitly shared producer and joint law.
Count a pair as one case. A case pins initial state, observer, horizon,
input history and realisation. Read study results at its specified
decision instant, or at the last committed snapshot through the horizon
for a completed trajectory. In a static study use the single activation.
Run the model's contracts at every selected activation in scope.

`given p;` restricts eligibility to cases satisfying Boolean p. Several
filters are conjunctive. Evaluate each with its own dependency and contract
checks. A false filter excludes the case. A failed operation is a diagnostic.
A filter cannot excuse a violated obligation needed to decide that filter.
Independent filters are demanded in stable use order. Only admitted cases
demand the target, records or expectation. Check scenario and study entry
obligations before filters and their postconditions for each completed
eligible case. All demanded checks retain their original scope.

For an experiment enumerate explicit finite sets and bounded integer
ranges unless the run specifies a sampling design. A singleton fixed
background needs no enumeration. A non-integer interval or stochastic
population requires an explicit finite case list or sampling law, sample
count, realisation keys and weights. Validate all selected points against
the domain. Preserve multiplicity for repeated samples by distinct case
IDs. Report the sampling design and excluded counts. An empty study
reports no eligible cases. Never substitute a representative value.

## R4. Interventions and recording

Each `intervene p` has exactly one `baseline` and one `treatment` clause.
Type check both as bindings to p. Instantiate two isolated alternatives
from the same decision boundary. Apply all baseline assignments together
in one and all treatment assignments together in the other. The comparison
is their joint effect. No implicit factorial expansion or sequencing
occurs. A time-varying rule requires an explicit event history.

Hold everything else fixed at the boundary, including the driver coupling,
unaffected data, policy versions and observation rights. Recompute affected
descendants independently. Do not copy outcomes between arms unless their
equality and failure behaviour are established. Preserve common random
keys for corresponding draws even when branches consume different draws.
A failed arm invalidates the comparison. Neither arm changes the caller's
initial snapshot.

In a paired study `baseline.x` and `treatment.x` select the corresponding
instance or case-local declaration x. Further projections use L3. Reject
these qualifiers outside a pair, on a non-case name or recursively.
In a filter, contract or expectation require explicit qualification of
arm-dependent reads. Unqualified shared bindings and constants are legal.
An instance's own definitions and contracts, inherited scenario items and
local definitions without arm qualifiers are interpreted separately per
arm. A local definition using qualifiers is a pair value and cannot itself
be arm-qualified. Apply the same rule to local premises. A filter
admits or excludes both arms together.

`record p;` selects an authorised output, accessible port, evaluated
premise or study definition. In a pair use an unqualified per-arm path
and return both values. No request grants a participant new information.
Retain case, arm, instant, units, actual dependencies and active
obligations. Difference evidence includes both observations, changed
bindings, the first divergent decision or value on each affected path,
and any unresolved attribution. Include an exact treatment-minus-baseline
difference where subtraction is defined and representable. Equality
of two observations alone cannot prove invariance.

Emit `MR-W001` for a recorded target without a structural value path from
any intervention. Emit `MR-W002` when such paths exist but all their
effects provably cancel on successful runs. Include control dependencies
and exclude mere validation dependencies from value paths. Preserve
validation effects separately. Neither warning suppresses a requested
result or proves a global causal claim.

## R5. Domain of a conclusion

Fix the background B from R1–R4, the selected uses, guard paths, numerical
interpretation and contracts. Keep asserted restrictions distinct from
proved facts. For a symbolic conditional derivation or support search,
B includes the **explicit successful-evaluation condition** D for all
selected operations and candidate predicates. D includes admission,
bounded intermediate values, branch-sensitive definedness and successful
checks. Hold D fixed across every candidate subset. Report D and any
unresolved feasibility or totality conditions with the result. A theorem
under D never asserts success on every raw input. A known mandatory
failure still follows F5. Do not silently drop failed runs from a sample.

`prove` and `find counterexample` quantify over the entire admitted
population under the stated input restrictions and filters. A universal
proof additionally requires definedness and discharge of applicable
obligations throughout that population. An actual evaluation failure is
a diagnostic and prevents claiming a successful exhaustive search.
An unknown path is an open obligation. A single fully valid counterexample
can still refute a universal. Distinguish an impossible required background
(an error), an empty study population (no inference) and an inconsistent
optional candidate subset (unusable for proof).

For a total Boolean H on the resulting universe U, decide the two sets
`Y = {w in U | H(w)}` and `N = {w in U | !H(w)}`. Every existential
claim needs a verified witness or existence proof. Emptiness requires
exhaustion or a sound exclusion proof.

| Y | N | Conclusion |
| --- | --- | --- |
| Inhabited | Empty | Entailed |
| Empty | Inhabited | Negation entailed |
| Inhabited | Inhabited | Contingent, with evidence of both outcomes |
| Empty | Empty | No admissible case, no entailment |
| Undecided on either side | Any compatible evidence | Preserve established facts and report the remaining question as unknown |

`expect` states H for a hypothesis. A false expectation is a finding.
`find counterexample` seeks any member of N. Return its complete replayable
bindings, eligibility, computed values and revisions. A search finding
none must distinguish nonempty exhaustive success from incomplete search
and empty scope. `prove` seeks entailment of the target or expectation.
Report refutation as soon as a member of N is established. This alone
does not entail the universal negation.

The source quantifier is over cases, including paths for stochastic
models. A probability, expectation or almost-sure claim requires a
typed operation defining that quantity under a pinned law. A finite sample
does not establish a universal law. For estimates preserve the population,
estimator, uncertainty method, weights, dependence assumptions and limits.
Never promote numerical tolerance to exact equality or proof.

## R6. Derivation and supports

`derive p;` selects one free or domain-restricted ordered input, parameter
or observation. Reject a fixed, inaccessible or unrelated path. For each
assignment u of all other free variables the answer is the set of values
x of p such that `B(x,u) && H(x,u)`. Preserve u, the applicable domain,
strict endpoints, branch guards, equality cases, units and D. A simplified
condition must be equivalent on that scope. A one-way bound must state
its direction. Retain an undecided comparison as a residual obligation
with its original expression and reason (`MR-O001`). Never divide by an
unknown sign without splitting the cases, including zero.

For `find minimal supports` let C be the finite set of candidate IDs.
A candidate contributes its Boolean definition. If the bound use has
an applicability guard g, its restriction is `!g || predicate`. A premise
declaration alone has guard true. For each subset S of C let U(S) be the
cases in B satisfying every restriction in S.

1. S is sufficient iff U(S) is inhabited and H holds throughout U(S).
   Record a consistency witness and proof. An empty U(S) cannot suffice.
2. S is inclusion-minimal iff sufficient and for each member a there
   is a case in U(S without a) violating H. Removing a restriction
   preserves all bindings and enlarges or preserves the domain. Thus
   these single removals exclude every proper sufficient subset.
3. Return every distinct inclusion-minimal set for a complete search.
   The empty support is valid when B alone suffices and is inhabited.
   Inclusion-minimality does not imply minimum cardinality.
4. `explain counterexamples` exposes the removal witnesses and failed
   alternatives. `explain derivation` exposes each implication, side
   condition, revision and proof dependency. Keep raw execution traces
   separate from sufficient sets.

## R7. Limits and reuse

Bind every answer to its query, domain, assumptions, revision set, units,
observer, time, arithmetic, law, evidence method and budget. A change to
any dependency invalidates reuse unless equivalence is established.
Bound work, retained evidence and frontier size. On exhaustion return
verified partial results, remaining obligations and limits reached.
Never describe an incomplete list as exhaustive. A resumable search
preserves the unexamined frontier and already certified results. Reject
resume against incompatible dependencies. Reordering candidates or
changing worker counts must preserve the complete mathematical answer.
