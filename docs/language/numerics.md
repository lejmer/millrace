# Numerical problems

[Edition 1](README.md) · [Library declarations](../../stdlib/std/numerics.mr) ·
[Runnable examples](../../examples/numerics/README.md)

## Selection and evidence

`eval FILE NAME --solve` requires a constant or zero-argument function
returning one of the canonical `std.numerics` records. Constructing the
record evaluates its fields and contracts. Solving applies its declared
method to its checked functions. An unsupported operation, contract
violation or failed trial ends the calculation. No substitute method or
penalty value is chosen. A local record with matching fields is ineligible.

All coordinates and function results use finite dimensionless `real`
values. Choose and document the reference units when normalising quantities.
Callbacks use the [real kernel interface](../design/computation.md#the-real-kernel-interface).
A derivative at a contract boundary describes the arithmetic formula.
It grants no permission to evaluate outside the contract.

The report and dataset metadata identify the problem type. JSON values
and exported tables follow the ordinary evaluation schema. The `solves`
table and summary counter refer to linear system evidence. A failed
calculation publishes no dataset. An undecided comparison is a successful
measurement with `resolved = false`. Never treat that candidate as confirmed.

## Deterministic rules

- `Integral` refines nested composite trapezoids with Simpson extrapolation.
  The absolute change between consecutive extrapolations divided by 15
  estimates the error for smooth integrands. It can miss narrow features.
  Vary bounds and resolution independently when validating an integral.
- `Root` uses bisection. Require continuity, a zero endpoint or opposite
  endpoint signs. The reported error is the largest distance to the ends
  of the final bracket, subject to reliable floating-point signs. A
  computed zero stops the search immediately.
- `Minimum` uses golden section under strict unimodality. It includes both
  bounds and reports the best evaluation and the final bracket width.
  Width is in parameter units. It is not a bound on the loss.
- Each of these methods uses an absolute tolerance and counts function
  evaluations including endpoints. At most 2²⁶ evaluations can be requested.
- `Derivative` computes the value and forward derivative at `point_value`.
  Active indicators, ties of min or max and square roots at zero fail.
- `Spectrum` inverts a transform with convention F(u) = ∫ exp(iux) f(x) dx.
  Supply its real and imaginary parts as `cosine` and `sine`. Require
  conjugate symmetry. The real part of the trapezoidal sum of
  F(u) exp(−iux) on u = j Δu for 0 ≤ j < N is scaled by Δu/π.
  Both endpoints have half weight. Use a power of two from 2 through 2¹⁸.
  The N samples start at `start` with spacing 2π/(N Δu).
  Check truncation and periodic aliasing separately.
- `Parabolic` advances in time to maturity t from zero to `horizon`.
  The generator applied to v gives drift × vₓ + variance × vₓₓ / 2
  − killing × v + source_term. Use terminal values at t = 0 and
  Dirichlet boundaries at each new level. The fully implicit update
  uses centred diffusion and one-sided drift in the generator direction.
  Require nonnegative variance and 1 + Δt × killing > 0. Use 3 through
  2¹⁸ nodes, at most 2²⁴ steps and at most 2²⁷ node-steps.
  The report gives the final grid. Refine spacing, boundaries and time
  step to assess discretisation error.

## Stochastic rules

Seeds are nonnegative integers. A fixed seed and input select the same
addresses within a method. Use distinct seeds for independent experiments.

`Expectation` integrates a response on the open unit square. One point
means independent sampling. Two means the average over a point and
its reflection. For larger powers of two use a randomly shifted rank-one
lattice with generators 1 and floor(0.6180339887498949 × points) rounded
up to an odd integer. Each replication receives a separate shift.
The reported standard error uses independent replication averages.
Allow 2 through 2²⁶ replications, at most 2²⁴ points per replication and
at most 2²⁷ evaluations.

`NoisyFit` compares 2 through 512 scalar candidates in declaration order.
The residual function receives a trial, an open uniform and an independent
standard normal. For each independent unit, multiply two independent
residuals for that trial. Under finite second moments this estimates the
square of its mean residual. Matched innovations across candidates allow
pairwise standard errors. The search starts at `first` units, then doubles
the prefix up to `maximum`, retaining earlier work. The candidate with the
lowest estimated loss must beat every competitor by more than `errors`
times the paired standard error. Use a fresh stream of `verification`
units to check the selected candidate against every competitor. Its
verification loss standard error times `errors` must also be at most
`width`. Report the candidate even on failure to separate, with
`resolved` true only if all three checks pass. The procedure does not
assign a confidence level to repeated comparisons.

Each stage requires at least two units and permits at most 2²⁴. The
sum of maximum and verification units times the square of the candidate
count cannot exceed 2²⁸. Evaluation count includes both halves of each
unit for all candidates in both stages.

## Numerical diagnostics

| Code | Meaning |
| --- | --- |
| MR-N001 | Callback includes an operation outside the specialised interface |
| MR-N002 | Unsafe derivative |
| MR-N003 | Evaluations exhausted before convergence |
| MR-N004 | Settings incompatible with the method |
| MR-N005 | Insufficient arithmetic resolution |
| MR-N006 | Endpoints do not bracket a root |
