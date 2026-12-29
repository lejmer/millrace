# Model computations and probability

Select a computation, bind its inputs and choose how to interpret it.
The same model can supply a simulated value and a calculation on its
generating graph. See the [language rules](../../docs/language/models.md#projections-and-binding)
and [release measurements](performance.md).

Build the CLI from the repository root with
`cargo build --locked --release -p millrace-cli`. Run the following commands
from the same directory.

## Start with a projection

```sh
target/release/millrace run examples/probability/calculus.mr Analysis
target/release/millrace run examples/probability/market.mr Analysis
target/release/millrace run examples/probability/coins.mr Pair
```

[calculus.mr](calculus.mr) leaves x open in a nested polynomial.
`polynomial(value)` selects x squared plus 3x plus 2. Passing that model
through a function and binding x to 4 gives 30. Applying the authored
`Differentiation` mapping first, then binding the dual input (4, 1),
gives the same value and derivative 11. Select `exponential` instead to
see the missing operation diagnostic. The mapping needs no exponential
rule while that output stays unused.

[market.mr](market.mr) uses the same standard normal Z in both prices.
`spread.result` is one realization. `spread via NormalLaw` follows both
prices to Z before sampling. The weights on that coordinate subtract,
so the mean is 20 and the variance is (5 - 3) squared, or 4. With two
independent coordinates the variance would be 25 + 9 = 34. A quotient
with a random denominator fails the handler's contract.

Import `std.probability.normal` to get the sampler, the mapping and its
result type together. The projection preserves the shared draw. Select
the interpreted result before asking for its moments.

```mr
def interpreted = spread via NormalLaw;
def distribution = interpreted.result;

out expected: real = distribution.mean();
out variance: real = distribution.var();
```

The same `Normal` value supports `distribution.pdf(value = 20.0)` and
`distribution.cf(frequency = 0.5)`. Import `std.probability.finite` alongside it
and `coin(probability = 0.25).mean()` resolves to the finite space's
method in the same scope.

[coins.mr](coins.mr) projects an ordered pair across two instances.
Running the CLI gives a single joint draw. The
[extraction tests](../../crates/millrace-frontend/tests/projections.rs)
use `ActivationWorker::fold_finite` on these same outputs. One prefix
probe plus four intermediate and sixteen terminal probes give exact
variances 3/4 and 3/8 and covariance 3/8. The budget counts probes.
Continuous draws and incompatible shared integer supports are errors.
Use `fold_samples` with an explicit range for a streaming sample instead.

## Compare exact finite measures

[std.probability.finite](../../stdlib/std/probability/finite.mr) describes
an outcome by its value and rational weight.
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

## Compare implementations

```sh
target/release/millrace eval examples/probability/sampling.mr packaged --solve
target/release/millrace eval examples/probability/sampling.mr cached --solve
```

Both versions specialize to the same six numerical operations as direct
calls. The checked variants also evaluate the sampler's open-unit predicate
with short-circuit semantics. Each test uses the same innovation design.

Use `std.probability.finite.compare` to compare complete finite rational masses.
`std.probability.approx_equal` checks a numerical tolerance.
`compare_interval` takes the limits of an independently constructed
interval for the difference and a practical tolerance. An interval wholly
inside the tolerance band is Consistent. One wholly outside on either side
is Different. A partial overlap is Inconclusive. Only exact comparison can
return Equivalent. Match the observable, units, inputs and horizon and
record the method, work and interval assumptions alongside the status.
