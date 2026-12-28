# Probability with ordinary Millrace functions

This is a design experiment for M10.8. It adds no language features. The
interesting question is what information a calculation needs before we
decide which declarations or operations deserve special treatment.

Build the CLI from the repository root with
`cargo build --locked --release -p millrace-cli`. Run the following commands
from the same directory.

## Start with a finite experiment

[finite.mr](finite.mr) describes an outcome by its value and rational weight.
A `Space<S, T>` pairs a configuration with a function that reads one such
outcome at a time. [study.mr](study.mr) uses a coin with probability 1/4.

```sh
target/release/millrace eval examples/probability/study.mr shared_variance
target/release/millrace eval examples/probability/study.mr independent_variance
target/release/millrace eval examples/probability/study.mr same_law
target/release/millrace eval examples/probability/study.mr expected_peak
```

| Calculation | Expected result | Reason |
| --- | --- | --- |
| Variance of X + X | 3/4 | Both uses read the same outcome. |
| Variance of X + Y | 3/8 | The product assigns independent coordinates, even with the same coin passed twice. |
| Compare masses | true | Splitting the successful outcome into two atoms preserves the law. Changing its probability to 1/2 fails the comparison. |
| Expected maximum of a two-step walk starting at zero | 5/16 | Up-up peaks at two, up-down at one, the other paths at zero. |

The product enumerates pairs lazily. An observable maps each outcome to a
number. One weighted expectation supports moments and point probabilities.
The walk reuses `std.iteration.scan` on each path. The programmer specifies
which coordinates are shared. Equality of marginal laws tells us nothing
about that choice.

`equivalent` compares exact masses at every value in the left support.
Both sides must have nonnegative weights summing to one, so equality there
leaves no mass for extra values on the right. Repeated and zero-weight
atoms are allowed. The comparison costs O(n(n + m)) for supports represented
by n and m atoms. It is a small reference calculation. Products grow
exponentially with the number of independent coordinates, and bounded
rational arithmetic can overflow. A failed evaluation supplies no verdict.

## Pass the generator before evaluating it

[sampling.mr](sampling.mr) uses S = a sqrt(U) for an open unit uniform U.
Its mean is 2a/3. Run the same model with two different inputs.

```sh
target/release/millrace run examples/probability/sampling.mr Terminal scale=1.25 u=0.25
target/release/millrace run examples/probability/sampling.mr Terminal scale=2.5 u=0.0625
target/release/millrace eval examples/probability/sampling.mr first_mean
target/release/millrace eval examples/probability/sampling.mr second_mean
```

Both realized prices are 0.625. The theoretical means are 5/6 and 5/3.
An ordinary function of the price alone has identical input in both cases.
It cannot recover either the generator or the joint dependence structure.

A `Transform<P, I, T>` stores parameters and a function. It needs a
distribution for its input. Here `mean` supplies an explicit uniform
midpoint rule. With 1,024 points it gives approximately 0.833336 and
1.666671. Exact enumeration, midpoint integration and randomized estimation
have different error guarantees. Keep the method visible to the caller.

## Share a checked sampler between simulation and pricing

```sh
target/release/millrace simulate examples/probability/sampling.mr --through 5
target/release/millrace eval examples/probability/sampling.mr matched --solve
target/release/millrace eval examples/probability/sampling.mr higher_order --solve
```

The mechanism's `sample` site obtains a draw through the existing `uses`
contract. The numerical experiment supplies the coordinates explicitly.
Both call `checked_sampler`. The two independent uniform coordinates in
the numerical design represent a price shock U and a random strike V.
The response is max(S − V, 0). This synthetic payoff has a simple independent
analytical check.

Given S = s, integration over V gives s²/2 below one and s − 1/2 above.
Integrating against 2s/a² on [0, a] gives 2a/3 − 1/2 + 1/(12a²) for a ≥ 1.
At a = 1.25 this is **29/75**. Seed 42 returned 0.3868613991 with standard
error 0.0004240192 across 256 independently shifted lattices of 64 points.
The difference is about 0.46 standard errors. A match for one payoff cannot
establish equality of laws. Reusing the same implementation on both sides
only tests execution consistency.

## What this tells us about M10.8

- Start with ordinary functions, explicit state and input distributions.
  Keep exact finite comparisons separate from evidence about selected
  observables. A test of a sampler against itself cannot validate its law.
- M10.8 needs automatic extraction from arbitrary model expressions.
  The explicit inputs here serve as a reference. A `sample` declaration
  directly inside a model currently fails with `MR-S003`. This example
  draws inside a mechanism.
- Fix general numerical specialization before adding probability-specific
  operations. `packaged` and `cached` are negative controls for `eval --solve`.
  Both report `MR-N001` at record construction. Replacing the two separate
  bounds on U with `std.random.open_unit(u)` also reports `MR-N001` at
  the short-circuit conjunction. Any optimization must preserve the order
  and failure sites of guards. The controls retain both strict bounds.
- The [release measurements](performance.md) show which representations
  can serve a repeated numerical calculation today.

## M10.8 requirements and proposed design

Adopting the library design depends on general compiler improvements in
M10.8. Specialize known callbacks and immutable records, eliminate transient
allocations where the value cannot escape, hoist invariant work under the
original guards and preserve short-circuit evaluation. Qualify the same
checked workload with records and separate arguments. Compare diagnostics,
replay, setup cost, steady-state cost and memory before adopting the API.

### Proposal for automatic extraction

Ask the compiler for the computation behind a selected expression in a
bound experiment. This is a query on semantic IR. A runtime value has
already lost the information the query needs. No surface syntax is settled.

1. Select one or more typed expression uses together. Resolve instance
   bindings and retain contracts, guards, units and diagnostic origins.
   Share the existing arithmetic graph and routine bodies. Keep ordered
   control flow inside routines, including branches that depend on draws.
2. Follow inputs to fixed bindings, available observations, state or
   primitive innovations. Each innovation retains its generating rule
   and coupling. Identify it by the runtime's logical draw identity,
   including its occurrence. A repeated use of one draw supplies one
   coordinate. Two independent draws from the same function supply two.
   Preserve dependence between distinct coordinates, including joint
   drivers and conditional sampling.
3. Produce a typed computation with explicit inputs plus the joint
   distribution of the unresolved random inputs. Together they describe
   the output law. Preserve a deterministic result as a point mass. If
   a required input has neither a value nor a distribution, report the
   unresolved binding. A sampler contract on a function does not make
   every explicit argument to that function random.
4. For a future state, require a starting information set and a target
   horizon. Retain the transition or simulation plan for random event
   counts and feedback. Keep the scheduler in control of effects and
   draw ordering. Never infer a future law from a single executed path.
   Fixing a known input differs from conditioning on an observed outcome.
5. Compile the selected computation and requested observable once. Reuse
   the plan across parameter changes that preserve its structure and
   guards. Keep compiler metadata out of the per-draw loop. An exact
   enumeration, analytical reduction and numerical estimate have separate
   applicability checks and evidence. A failed contract is a failed
   calculation, never a silently discarded sample.

A first acceptance test should extract the joint law of `X + X` and
`X + Y` for independent quarter-probability coins X and Y. In addition
to the variances above, the covariance must be 3/8. Extracting only the
two marginal laws would lose this test. Then check the same identities
across a helper call, a guarded branch, a nested instance and successive
occurrences of one sampling site.
