# Mathematical expressions

**Design draft · v0.1** · [Graph semantics](graph.md) · [Framework axioms](axioms.md)

A fund can want another SEK 24 of an asset while its trading rule submits
zero lots. Which quantity should a sensitivity calculation describe? Millrace
gives each quantity its own expression and records the assumptions connecting
them. This lets a researcher follow a result from a formula through a decision
rule and identify exactly where a prediction changes.

This specification defines the expression semantics of the
[Millrace language](language.md) for all frontends. The notation is
illustrative. Concrete source syntax, storage, solver choice and the
client encoding remain open.

## 1. Expressions inside mechanisms

An **expression** is a pure calculation over declared inputs at a particular
activation. Each mechanism has a finite directed acyclic graph of expressions.
Operands point to their consumers. Multiple outputs can share a subexpression.
A root names a result and its use, such as a port value, guard, proposed state
component, request payload, invariant, drift coefficient or solver residual.

For a mechanism $v$ at $\tau=(t,k)$, evaluation uses an immutable environment

$$
\rho_{v,\tau}=(\tau,x_v^-,u_v,\theta_v,\xi_v).
$$

These are the instant, pre-batch state, delivered inputs, resolved parameters
and permitted driver realisations in the [transition rule](graph.md).
An expression may read only bindings made available to this mechanism for
this purpose. It cannot consume a message, draw a fresh sample, advance time,
write a balance or commit an order. The enclosing mechanism owns those actions.

A feedback loop in the economic graph can still use acyclic expressions.
For a recurrence, read the previous committed state and propose the next
state. For a simultaneous system, bind trial values $z$ and evaluate the
residual $F(z,u)$. The graph's joint solution rule selects and validates a
solution. A cyclic expression definition without either interpretation is
invalid.

### Identity and scope

In Rust, `ExpressionId` identifies a definition in Expression IR. Each
`RootId` in Model IR names an output use pointing to one `ExpressionId`.
Other expressions refer directly to the definition through
`OperandIr::Expression`. The ordered operands distinguish two uses even in
`x - x`. Several output roots may share one lowered step. A `PlanStepId` is
local to a plan and cannot identify the original definition across builds.

| Identity | What it distinguishes |
| --- | --- |
| Definition ID and revision | The authored equation and its history |
| Binding ID | A particular input, parameter, state field, bound index or driver component |
| Instance ID and root ID | Which mechanism and which result use the equation |
| Evaluation ID | Run, activation, instance, root and evaluation occurrence, including solver trials when relevant |

Two funds may use the same equation. They have separate bindings for their
wealth. Two economically distinct parameters remain independently addressable
even when their values happen to agree. A compiler may share equivalent work
while preserving each use, source location and assumption reference.

## 2. A small expression language

The following constructors are sufficient for the examples in this draft.
Each operation has a stable name, typed signature, domain of definition,
evaluation rule and declared analytical capabilities.

| Form | Meaning |
| --- | --- |
| `literal(value, type)` | A typed mathematical constant such as zero SEK |
| `read(binding)` | A declared value in the environment or local scope |
| `apply(op, args...)` | A pure primitive or named, versioned function |
| `if(condition, yes, no)` | Evaluate the condition and exactly one branch |
| `let(binding, value, body)` | Bind an evaluated value once in a lexical scope |
| `record(fields)` and `field(record, name)` | Construct and project structured values |
| `reduce(op, index, domain, body, identity)` | Aggregate over a finite, declared index domain |

Arithmetic, comparison, Boolean operations, indexing, elementary functions,
rounding and unit conversions use `apply`. Short-circuit conjunction and
disjunction expand to `if`. A reduction declares how it orders values when
the operator or numerical representation makes order significant. The
identity defines the empty result. A changing constituent set is itself a
dependency.

A function implemented in Rust can be opaque to symbolic analysis. It must
still declare all inputs, its domain, output types, failure modes, version and
assumptions. Absent a more precise declaration, every argument may influence
every output. An unavailable derivative is **unknown**. Returning zero would
invent an independence claim.

### Types and domains

Write $\Gamma\vdash e:T$ for a well-typed expression in a declaration
environment. A quantity type carries a number domain, units and economic
identities. The representation also distinguishes booleans, instants,
durations, identifiers, records, optional values and indexed collections.

| Expression | Result or obligation |
| --- | --- |
| `Price<SEK,B> × Shares<B>` | `Money<SEK>` |
| `Money<SEK> / Price<SEK,B>` | Quantity of B shares, potentially fractional, with a nonzero price |
| `Price<SEK,B> × Shares<A>` | Reject the instrument mismatch |
| `Money<EUR> + Money<SEK>` | Require an explicit conversion at a declared rate and instant |
| `Instant − Instant` | Duration on compatible clocks |
| `if(c, x, y)` | Boolean condition and branches with a common declared type |
| `log(x)` | A positive, dimensionless argument |

A value in shares can be mathematically valid and inadmissible for an order.
Check the lot grid at the order boundary. Similarly, a continuous price
estimate may need an explicit tick rule before submission. The model supplies
the rounding convention, effective schedule and treatment of ties.

A sensitivity to an indexed position must name the instrument and index
set. Addition of indexed values requires compatible identities and explicit
alignment. Reducing a portfolio to a single monetary value requires a common
currency, valuation instant and treatment of missing constituents.

Use literals for mathematical structure. An economic choice such as a
minimum order, a target weight or a day-count convention must resolve to a
named catalogue entry even if it is constant in one build.

### Numerical semantics

Separate the economic unit and identities, the mathematical number system
and the representation of its components. A backend can specialise storage
and instructions while preserving the declared range, rounding and failures.
The Rust API, future written language and generated programs share these
rules. An execution plan can mix domains.

| Domain | Component representation | M1.3.1 |
| --- | --- | --- |
| Integer | Signed 64-bit integer | Supported |
| Rational | Reduced pair of signed 64-bit integers | Supported |
| Approximate real | Binary64 | Planned |
| Complex with approximate components | Two binary64 components | Planned |
| Complex with exact components | Two bounded rational components | Planned |

The type checker owns the valid signatures. Complex arithmetic and equality
will require compatible components and units. Complex values have no
canonical ordering. Reject direct `Greater`, `Max` and `Floor` on them.
A model can explicitly choose a real projection if the intended operation
is defined there. Conversions between exact and approximate domains must
state their precision and rounding. An overflowing exact operation cannot
silently switch to floating point.

**M1 bounded exact arithmetic.** Integers and rational numerators range
from $-2^{63}$ through $2^{63}-1$. Input denominators must lie between 1
and $2^{63}-1$. Reduce ratios to coprime components with positive denominator.
Represent zero as $0/1$. Exact integer inputs to a rational binding use
denominator 1. Booleans have a separate type.

- Check integer sums, differences and products. Multiplication with a
  rational operand produces a rational. Division always produces a rational
  and fails for an active zero divisor. Compare by exact cross products.
- Reduce each rational primitive before checking its result against the
  component bounds. Use signed 128-bit intermediates, factor out the common
  denominator divisor for sums and cross-cancel products and quotients.
  Preserve the original operation order. A later cancellation cannot rescue
  an earlier primitive whose reduced result overflowed.
- Floor rounds towards negative infinity, so floor of $-1/2$ is $-1$.
  Preserve sub-öre amounts up to explicit rounding. Comparisons and lot
  thresholds use no tolerance.
- Validate declarations and input domains independently of expression
  demand. Check arithmetic failures only on demanded paths. Preserve the
  [backend failure identities](architecture.md#ar04-a-replaceable-kernel-backend).

The [exact primitives](../../crates/millrace-numerics) expose canonical
rationals to the backend. Arbitrary precision is reserved for differential
tests of these bounded operations.

### Compile-time facts

The [type checker](../../crates/millrace-type-checker) computes operand
compatibility and result types over semantic IR. The optional
[value pass](../../crates/millrace-value-analysis) borrows the same
validated selection. It tracks exact literals and fixed inputs, positivity
from binding domains, and positive sums and products. A branch retains
only facts justified on both arms. Unselected expressions have no table
entry. A selected expression with insufficient evidence has an unknown
value. Neither case establishes a contradiction.

Follow direct operand edges, including each guard and both arms, to the
typed bindings and their assumption revisions. These are conservative
dependencies. Finding a minimal proof requires separate reasoning. A fact
holds on successful evaluation and cannot by itself justify eliminating
an overflow check or forcing an inactive arm. Future conditional facts must
record the path on which they hold. Intervals, finite sets, symbolic
relations and contradictions are planned extensions.

### Partial functions and missing observations

Evaluation of a well-typed expression under a valid activation yields a value
or a diagnostic with the failing operation, operands, source and violated
condition, subject to observation permissions. Represent legitimate absence
explicitly, for example as `Option<Price<SEK,B>>`. A missing quote, a quote
of zero and a failed calculation have different meanings.

Check both branches statically for types, bindings and permissions. Discharge
domain obligations under the branch guard, or check them at evaluation.
For example, `if(q > 0, cash / q, fallback)` does not divide by zero
when $q=0$. The fallback must have the quotient's type. Hoisting the division
outside the branch would change the program.

## 3. Dependencies and explanations

For each root retain three kinds of evidence.

1. **Declared dependencies** include reads in all branches, guards, index
   sets, eligibility filters, parameter references and driver IDs. Record
   the reason for each dependency. A mechanism's activation rule can control
   whether a root runs even if its value expression never reads the trigger.
2. **Realised dependencies** identify the input versions, decisions and
   operations actually used for one evaluation. A trace can be reconstructed
   by replay under the run's declared guarantees.
3. **Analytical conclusions** state what follows on a specified domain under
   named assumptions. A dependency can cancel algebraically. A derivative can
   vanish locally while a finite intervention changes the output.

[Result v1](results.md) reconstructs realised dependencies for one
committed decision. Its ordered operand references retain separate uses
of shared definitions. Follow the branch guard and selected operand when
tracing a particular root. Other outputs can independently demand an
expression skipped by that branch.

For a conditional $e=\operatorname{if}(c,a,b)$ the syntactic read set is

$$
D(e)=D(c)\cup D(a)\cup D(b).
$$

When $c$ evaluates to true the realised reads are those of $c$ and $a$.
Guard dependencies must survive in the explanation even when both branches
produce the same value in this run.

Project current input reads and control dependencies to the graph's $R_v^0$
for same-batch outputs. Follow state updates, delayed delivery and scheduled
effects to derive $R_v^+$ for later influence. A current input that updates
state can affect both relations. Include the enclosing mechanism's effects
and carry conservative annotations through opaque calls. An optimiser must
not erase the author's dependency graph or weaken an access restriction.

A shared innovation enters through one identified driver realisation.
If two outputs consume the same draw $Z$, then $Z-Z=0$ for finite real
values. Two draws $Z_1,Z_2$ with the same marginal law are distinct bindings.
Neither identity nor independence follows from matching distributions.

## 4. Symbolic reasoning

See [sensitivity and interventions](research.md#sensitivity-and-interventions)
for the implemented scalar derivative rules, one-sided limits and
boundaries that require a finite rerun.

The [assumption system](assumptions.md) defines how to resolve the premises
of a derivation and check whether a different set also supports its conclusion.

### Rewriting under assumptions

Record a rewrite as a conditional equivalence under a set of assumptions
$\mathcal A$ and a numerical interpretation $M$.

$$
\mathcal A \vdash e \equiv_M e'.
$$

On the stated domain the two expressions must have compatible types, the
same definedness and equal values wherever defined. Preserve economically
significant diagnostics. When an obligation remains unproved, keep the
original expression or introduce a guarded rewrite with a valid fallback.
Retain the original root, rule, premises and proof status.

| Candidate rewrite | Required check |
| --- | --- |
| $x/x \to 1$ | $x$ is defined, finite and nonzero |
| $0\cdot e \to 0$ | $e$ is defined and finite, and the zero has the product's units |
| $\sqrt{x^2}\to x$ | In real arithmetic require $x\ge0$. Otherwise use the absolute value. |
| $(a+b)+c\to a+(b+c)$ | Valid for exact reals. Floating-point replay may change. |
| `if(c, x, x) → x` | Evaluating $c$ cannot fail and its original control provenance is retained |

Keep exact mathematical analysis distinct from finite-precision execution.
For example, a rounded amount can cross a lot threshold because of a single
representation error. Any approximate rewrite needs its own error contract
and manifest entry. An intervention that changes a premise invalidates every
cached deduction that used it.

### Differentiation and finite changes

A sensitivity query names the root, variable, feasible domain, reference
point, held-fixed bindings, horizon and treatment of random inputs. For a
scalar output $y$ and input $x$, the units of $\partial y/\partial x$ are
the units of $y$ divided by those of $x$.

On smooth regions use the chain rule through every dependency, including
multiple uses of a shared operand. For a joint solution $F(z,u)=0$, local
implicit differentiation gives

$$
\frac{\partial z}{\partial u}
= -\left(\frac{\partial F}{\partial z}\right)^{-1}
    \frac{\partial F}{\partial u}.
$$

This requires a differentiable residual, a nonsingular state Jacobian and
a locally consistent solution branch. Solve the linear system in numerical
work. If a premise fails, report the limitation or analyse the branches
separately.

For guard switches, ticks, lots, defaults and event reordering, identify
the regions, boundary values and feasible one-sided limits. For a discrete
intervention compare $y(x')-y(x)$ at admissible inputs. A derivative through
one fixed event sequence need not describe the change when a different
event fires first.

Distinguish a derivative of a realised path from a derivative of an
expectation. For $U$ uniform on $[0,1]$ and $0<p<1$, consider

$$
Y(p,U)=\mathbf{1}_{\{U<p\}}.
$$

At fixed $p$ its pathwise derivative is zero almost surely. Yet
$\mathbb E[Y]=p$ has derivative one. Interchanging expectation and
differentiation requires justification. Record whether a result follows
from a symbolic argument, a numerical approximation or a simulation estimate.

### Deriving conditions from decisions

Start with a predicate on a named output and work backwards through its
expression. Record each step as an equivalence, a necessary condition or a
sufficient condition. Preserve the direction of each implication. For a
conditional, split the query into the two branch domains.

$$
\operatorname{if}(c,a,b)\ge h
\iff (c\land a\ge h)\lor(\neg c\land b\ge h).
$$

Interpret each comparison only on its guarded domain. To divide an inequality
by a parameter, establish its sign or split into positive, negative and zero
cases. At a rounding boundary retain strict versus inclusive inequalities.
For an opaque operation without a suitable rule, return the remaining
predicate as an open obligation. A search budget may limit case splitting.
Report any unexplored regions rather than treating them as impossible.

### Threshold derivation in M3.1

`derive_threshold(selection, query, background, max_steps)` asks whether
a named quantitative output is at least an exact rational in its declared
unit. The background fixes selected columns for this question. All uses
of one column receive the same value. A designated numeric input can
remain symbolic as a parameter. Other unbound inputs may occur on the
left of a comparison or in a guard. A fixed declaration keeps its
original value. Reject duplicate or unknown assignments, a parameter
that is already fixed, invalid domains and mismatched output units.

The [forward pass](../../crates/millrace-symbolic-analysis/src/facts.rs)
summarises each operand once as a constant, an affine function of the
parameter, a Boolean, an unknown or an arithmetic failure. Failures stay
local to the path that demands the operation. For example, an overflowing
cost on a closed venue cannot invalidate the closed result. Positive
parameter facts come from the validated binding domain.

The [backwards pass](../../crates/millrace-symbolic-analysis/src/derive.rs)
starts at step zero. A step compares its original operand with
$h=a+b p$ where $p$ is the optional parameter. The bound has the operand's
unit, so the coefficient converts parameter units into operand units.
`step_type` resolves the original type. The right side can be fractional
even against an integer operand.

| Expression | Equivalent condition on successful evaluation |
| --- | --- |
| Conditional | Select the predicate for the active arm, preserving the original guard. Follow only the chosen arm for a known guard. |
| Floor | For a constant bound, $\lfloor x\rfloor\ge h$ gives $x\ge\lceil h\rceil$ and $\lfloor x\rfloor\le h$ gives $x<\lfloor h\rfloor+1$. Apply the corresponding strict rules as well. |
| Maximum | A lower bound needs either operand. An upper bound needs both. A known comparison may settle the result or leave only the other comparison. |
| Sum or difference | Move a known affine operand across the relation. Reverse direction when isolating a subtrahend. |
| Product | Divide through a known nonzero constant, reversing for a negative factor. Compare zero directly for a zero factor. |
| Quotient | Multiply through a denominator with established sign when the resulting bound is affine. Reverse for a negative denominator. |

All completed steps are equivalences. `conclusion(index)` follows
unconditional steps to a truth value, input constraint, guarded choice,
conjunction, disjunction or open predicate. Child indices form a graph.
A shared operand can reuse a previous rewrite only for the same comparison
and exact bound within this query. The guard remains on the incoming path.
Use the retained selection to follow folded operands back to their
bindings. Re-derive after changing a fixed value, revision or selection.

A positive step budget bounds retained comparisons, including both
children of a split. If either child would exceed the budget, keep the
parent predicate open. Other open reasons include unresolved signs,
non-affine bounds, symbolic rounding and bounded arithmetic errors.
An operation rejected during semantic validation still produces its
original compiler diagnostic. `is_complete()` says that no rewrite
obligations remain. It does not certify that every input is admissible,
that the root is defined everywhere or that an empirical claim is true.
For example, substituting a lot size into `AffineBound::at` is arithmetic
only. The caller must enforce the parameter domain and guard.

## 5. Worked example — a cross-asset trading threshold

A fund starts at target weights $w_A,w_B$ in two assets denominated in SEK.
The rest is cash. We ask how a return in A affects the fund's demand for B.
The following are **scenario declarations**. Their IDs let an experiment
change a premise without editing the equation.

| ID | Assumption or binding |
| --- | --- |
| `fund.initial` | Initial wealth $W>0$ in SEK, with positions exactly at target |
| `fund.weights` | Fixed positive weights with $w_A+w_B\le1$ |
| `shock.A` | A earns simple return $r>-1$ over the interval. Vary $r$ alone. B earns zero. |
| `fund.flows` | No external flows, distributions, cash interest or costs during the interval |
| `decision.available` | The fund observes both marks before one rebalance decision |
| `venue.B` | A constant price $p_B>0$ in SEK per share and a lot size $L_B>0$ in shares per lot |
| `order.policy` | On the buy side, submit the largest whole number of lots within the target purchase. No other limit binds in the tested region. |

### Desired trade

After the move in A, marked wealth is $W'=W(1+w_A r)$. The value of the
existing position in B is still $w_B W$. The signed target adjustment is

$$
Q_B=w_B W'-w_B W=Ww_Aw_Br,
\qquad
\frac{\partial Q_B}{\partial r}=Ww_Aw_B>0.
$$

The cancellation uses the initial allocation and unchanged B price.
A fund initially overweight B can still have a positive sensitivity while
wanting to sell B. Preserve the premises when recording the sign of the
trade separately from the sign of its sensitivity.

### Submitted buy quantity

Let $c_B=p_B L_B$ be the cost per lot. Expressing the order as a count
of lots, with the floor taken in units of one lot, gives

$$
n_B(r)=\left\lfloor
\frac{\max(0,Q_B)}{c_B}
\right\rfloor.
$$

The order root depends on the price and lot size even though the simplified
target adjustment does not. A typed surface representation could read

```text
wealth_after = W * (1 + w_A * r)
target_B     = w_B * wealth_after
adjustment_B = target_B - w_B * W
buy_B        = max(zero_SEK, adjustment_B)
lots_B       = floor_to_grid(buy_B / (price_B * lot_size_B), one_lot)
```

For integer $m\ge1$ in the feasible region, remove the floor using
$\lfloor x\rfloor\ge m\iff x\ge m$. The lot cost is positive, so multiplying
preserves the inequality. The required cost of $m$ lots is strictly positive,
which excludes the zero branch of the maximum. Finally $Ww_Aw_B>0$, so

$$
n_B(r)\ge m
\quad\Longleftrightarrow\quad
r\ge r_m=\frac{m p_B L_B}{Ww_Aw_B}.
$$

The formula does not cover zero weights. If either weight is zero then
$Q_B=0$ under the same initial-allocation rule and no positive threshold
exists. For positive weights the step function has derivative zero between thresholds
and jumps by one lot at each positive threshold. A search restricted to
nonzero local derivatives would miss this dependency.

Take $W=100{,}000$ SEK, $w_A=0.4$, $w_B=0.3$, $p_B=25$ SEK per share and
$L_B=1$ share per lot. The first threshold is $1/480$, about $0.20833\%$.

| Return in A | Desired purchase of B | Buy lots | Order value at the mark |
| --- | ---: | ---: | ---: |
| 0.20% | SEK 24 | 0 | SEK 0 |
| Exactly $1/480$ | SEK 25 | 1 | SEK 25 |
| 0.40% | SEK 48 | 1 | SEK 25 |
| 0.50% | SEK 60 | 2 | SEK 50 |

Changing only $L_B$ to two shares per lot doubles the first threshold to
$1/240$. At a return of 0.40% the desired purchase remains SEK 48 and the
buy quantity falls to zero. This intervention isolates the order rule.
Recomputing the fund's policy in response to a venue change would answer
a different question.

### What the generator may claim

The calculation predicts a threshold in **submitted buy demand** conditional
on the listed premises. Testing it requires decision-time observations of
weights, wealth, marks, lot rules and submitted orders, including decisions
with zero orders. For eligible decisions just below the first threshold the
rule predicts zero buy lots. At the threshold it predicts one. A verified
contradiction challenges the joint specification. If the requisite inputs
are hidden, label this a simulation finding or specify and validate a proxy
model before testing it on market data.

A fill requires a counterparty and a matching mechanism. A return prediction
also requires a price response, an information set and a horizon. Neither
follows from the sign of the desired adjustment.

## 6. Analysis results and conformance

A result must be usable by both a hypothesis generator and an external
inspector. Expose stable references rather than Rust object addresses.

| Field | Required contents |
| --- | --- |
| Subject | Model revision, instance, original root, quantity type and units |
| Query | Analysis operation, variable or intervention, domain, fixed inputs, horizon and driver coupling where applicable |
| Result | Expression, region, sign, threshold, estimate or explicit reason the operation is unsupported |
| Justification | Assumption IDs, derivation steps, discharged and outstanding conditions, numerical interpretation |
| Evidence | Proof status, run or trace references for numerical results, uncertainty where applicable |
| Visibility | Permitted audience, observation requirements and any restricted dependencies |

A client should be able to select the order root, follow the derivation back
to the wealth calculation and inspect the assumptions behind the threshold.
Enforce the same information restrictions on explanations as on values.

The following checks define a minimum target for an implementation.

| Check | Expected behaviour |
| --- | --- |
| Read an unauthorised input in a dormant branch | Reject the binding even when the branch is inactive |
| Guard a division by zero with a valid fallback | Evaluate only the fallback at zero and retain the guard in the trace |
| Replace one weight by a different parameter with the same value | Distinguish the bindings and allow independent interventions |
| Share one shock across two consumers | Reuse the identified realisation. Preserve distinct draws when only the laws match. |
| Differentiate $x\cdot x$ with a shared input node | Accumulate both contributions to obtain $2x$ |
| Analyse the indicator above | Distinguish the almost-sure pathwise derivative from the derivative of the mean |
| Change the lot size | Invalidate the threshold calculation, preserve the desired adjustment and reproduce the table under the original policy |
| Revisit the [deadline example](graph.md) | For $g=\max(0,100-f)$ report slopes $-1$ below SEK 100 and $0$ above it, with unequal one-sided slopes at equality. Treat event priority as a discrete intervention. |
