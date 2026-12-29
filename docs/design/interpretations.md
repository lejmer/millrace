# M10.8 — Model values and interpretations

## Decisions

An instance owns state, observations and innovation sites. A projection selects
a computation within that instance. A law describes its results under a joint
input measure. Equal laws imply neither shared draws nor interchangeable
computations. Keep these distinctions in the existing model, expression and
assumption IR. No new law declaration, expression quotation type, implicit
resampling, operator overloading or trait protocol is needed.

- A nested instance binds its required ports by name. An explicit `x = _`
  leaves an input open. Omission retains the ordinary default or missing
  argument diagnostic. An open parameter keeps its fixed-within-run
  constraint. Observation permissions still apply.
- `asset.price` demands a published value. `asset(price)` selects its
  computation. Resolve projection arguments against the published outputs
  and visible module symbols. Use `self(domestic.price / foreign.price)`
  in the enclosing declarative scope for combinations. No access to private
  child members. Preserve each selected output's obligations.
- `asset(price, volatility)` selects an ordered pair. Declaration order is
  immaterial. One selection returns its own type, even if already a tuple.
  Use structural signatures such as `model(x: real) -> (real, real)`.
  Remaining inputs are named. Model values can be stored, returned and
  passed through ordinary functions. No implicit scalar conversion.
- `.bind(x = 4.0)` returns a new handle with fewer open inputs. Disallow
  duplicate, unknown and mistyped arguments. Binding never runs a model.
  `.result` demands the selected result of a closed handle in the current
  activation, with ordinary model clocks, permissions, checks and memoization.
  It cannot advance a clock or authorize effects. A contract's bare `result`
  retains its existing lexical meaning.
- Keep immutable routines in the pinned program arena. Use stable indices
  within the revision, retain the owner for escaped values and keep bound
  arguments separate. Distinguish declaration, instance, use, activation,
  coupling group and occurrence. Rebinding preserves primitive innovations
  within a realization. A different parameterization can change a derived
  draw. Never cache across changed dependencies or use a pointer as a seed.

## Typed mappings

A mapping with an arrow interprets computations. Data mappings retain their
existing meaning. The following example illustrates the intended interface.

```millrace
mapping Differentiation: real -> Dual
{
    constant: constant;
    +: add;
    -: negate;
    -: subtract;
    *: multiply;
    exp: exponential;
}

model Analysis
{
    model polynomial: Polynomial(x = _);

    def differentiated = polynomial(value) via Differentiation;

    def evaluated =
        differentiated.bind(
            x = Dual
            {
                value = 4.0,
                derivative = 1.0,
            },
        );

    out slope: real = evaluated.result.derivative;
}
```

Resolve each source operation by identity and its typed operands and result.
Select a unique ordinary handler matching the transformed signature in
operand order. Unary minus and subtraction differ in arity. Preserve units,
shape, orientation and every unaffected type. Transform matching inputs,
results and tuple components. A constant lift accepts the original type.
An innovation handler also receives a stable coordinate identity. Preserve
ordinary function contracts. A named handler can replace a specific resolved
function without explicit contracts. Reject attempts to replace a
contracted helper because this would drop the checks. Otherwise recursively transform its body. Never recursively
interpret the implementation of the handler.

Demand analysis starts at the selected expression uses. Keep lazy branches,
short circuits, loops and assertion order. Exclude only paths established
unreachable under valid premises. Mapped control decisions must yield bool.
An unsupported reachable primitive, ambiguous rule or unresolved dependency
is an error. Point to the original operation and selection. Check static
targets during compilation, dynamic targets before repeated execution.
No implicit approximation, fallback or interpretation chaining. Higher-order
uses select a precompiled target by handle. They never search for an operator
implementation during a draw. Handler preconditions can restrict operands further, for example
division of a Gaussian by a deterministic nonzero denominator.

## Scientific acceptance

Extract the generator before evaluating the selection. Trace through helper
calls and nested instances to fixed values, information available at the
selection instant and the joint primitive innovations. Preserve conditional
sampling and shared drivers. A known value has a point mass. Conditioning
on an event requires separate evidence. Future-state requests require the
initial information, horizon and transition plan. Never derive a future law
from a single trajectory.

- For independent quarter-probability indicators X and Y, check the joint
  selection (X + X, X + Y). Variances are 3/4 and 3/8, covariance is 3/8.
- For a shared standard normal Z, the difference between 100 + 5Z and
  80 + 3Z has mean 20 and variance 4. Independent sites give variance 34.
  Reject a general ratio in an affine Gaussian interpretation.
- For x² + 3x + 2 at 4, dual propagation gives (30, 11). An unused
  exponential output requires no exponential handler.
- Distinguish exact equivalence, numerical error and statistical evidence.
  Compare independently derived calculations at matched inputs and report
  method, tolerances, work, uncertainty and failures separately. A sampler
  tested against itself establishes no independent validation.

Use named arguments by default. Prefer snake_case functions including
`mean`, `var`, `stdev`, `covar`, `corr`, `pmf`, `pdf`, `cf`,
`laplace_transform`, `fourier_transform`, `fft` and `approx_equal`.
Use log forms where defined. Use ordinary enum values for evidence status.
Keep domain algorithms in libraries and specialize immutable records,
known callbacks and guarded control flow in the general compiler.

## Interfaces and limits

Use [std.probability.normal](../../stdlib/std/probability/normal.mr) for
affine functions of joint normal innovations. The sampler is `normal`.
Applying `NormalLaw` to a projection produces a computation whose
`result` has type `Normal`. Methods such as `mean()`, `pdf(value = x)`
and `corr(other = y)` belong to this type. Compare coefficients only
within a common graph. Each coefficient has a graph-local coordinate
identity. A deterministic input has no nonzero coefficients. Multiplication
requires at least one deterministic argument. The denominator of a division
must be deterministic and nonzero. A random mean may depend affinely on
other sites. A standard deviation must be deterministic and positive.
The characteristic function uses the positive sign, the Laplace transform
the negative sign and the logarithmic characteristic function uses continuous
phase from zero. Point masses have a CDF and no ordinary density.

[std.probability.finite](../../stdlib/std/probability/finite.mr) exposes
weighted outcomes and exact comparisons. Zero mass has no finite logarithm,
so `log_pmf` returns `none` there. [std.probability](../../stdlib/std/probability.mr)
separates tolerances from evidence. `EvidenceStatus` belongs to the standard
prelude and is a normal enum in patterns. The interval supplied to
`compare_interval` must be for the difference between matched observables.
A comparison based on estimated intervals cannot return `Equivalent`.

The [worker](../../crates/millrace-studies/src/selection.rs) folds bounded
ranges of replay points or finite integer innovations over jointly selected
outputs. A fold keeps the current replay point. Its callback sees an ordered,
borrowed row. Avoid side effects in callbacks since a later failed branch
invalidates the fold. A finite probe restarts the checked computation with
one more coordinate fixed. A branch that never inspects a coordinate pays
no work for it. Reject incompatible bounds in a shared group, continuous
inputs, arithmetic overflow and exhausted budgets.

The scope of a projection is a single activation. For path-dependent
questions use the scheduler to specify the evolution and horizon. Neither
a state read nor a projection supplies an implicit transition kernel.
Library mappings are explicit claims about the source samplers. A handler
can be wrong even when it is well typed. Compare the selected computation
and the interpretation independently before relying on such a claim.
