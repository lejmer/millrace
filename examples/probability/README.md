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
- Preserve random identities at sampling sites. For automatic analysis of
  a model output, the compiler already sees the original dependencies.
  Decide whether users need that query after trying explicit joint inputs.
  A `sample` declaration directly inside a model currently fails with
  `MR-S003`. This example draws inside a mechanism.
- Fix general numerical specialization before adding probability-specific
  operations. `packaged` and `cached` are negative controls for `eval --solve`.
  Both report `MR-N001` at record construction. Replacing the two separate
  bounds on U with `std.random.open_unit(u)` also reports `MR-N001` at
  the short-circuit conjunction. Any optimization must preserve the order
  and failure sites of guards. The controls retain both strict bounds.
- The [release measurements](performance.md) show which representations
  can serve a repeated numerical calculation today.
